//! A small gateway between coding agents and an OpenAI-compatible model server.
//!
//! `server` accepts, `routes` decides what a request may do, `rewrite` changes chat
//! requests, `http` passes them on, and `views` shows what has happened.

pub mod auth;
pub mod config;
pub mod engine;
pub mod engine_log;
mod hints;
mod hold;
mod host;
pub mod http;
mod knowledge;
mod markers;
pub mod rewrite;
pub mod routes;
mod sampler;
mod server;
pub mod stats;
mod switch;
mod usage;
mod views;
mod watch;

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use sarissio_common::history;
use sarissio_common::json::Json;
use sarissio_common::named;
use sarissio_common::redact::redact;
use sarissio_common::tls::Conn;

use config::Config;
use rewrite::{Report, Rewriter};
use routes::Route;
use stats::Stats;
use switch::{Hold, Models};

/// Claude Code lists only models with "claude" in their id, so ours are given to it behind this.
const FOR_CLAUDE: &str = "claude-sarissio-";

pub struct Gateway {
    config: Config,
    rewriter: Mutex<Rewriter>,
    stats: Mutex<Stats>,
    models: Option<Models>,
    /// Whether the model server is SGLang, once it has answered.
    sglang: OnceLock<bool>,
}

/// A thread that panicked must not take the others down with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl Gateway {
    pub fn new(config: Config) -> Arc<Self> {
        Arc::new(Self {
            models: config.control.clone().map(Models::new),
            config,
            rewriter: Mutex::default(),
            stats: Mutex::default(),
            sglang: OnceLock::new(),
        })
    }

    /// The request line and headers. Read before a place is taken, so that a connection
    /// which sends nothing holds none.
    fn hear<'a>(&self, client: &'a Conn) -> io::Result<http::Head<'a>> {
        let limits = self.config.limits;
        client.tcp().set_read_timeout(Some(limits.read))?;
        client.tcp().set_write_timeout(Some(limits.write))?;
        http::read_head(client)
    }

    fn handle(&self, client: &Conn, head: http::Head<'_>) {
        // The password is checked before the body is read.
        let mut who = None;
        let mut limited = false;
        if let Some(key) = &self.config.key {
            let reading = matches!(head.method.as_str(), "GET" | "HEAD") && Route::open(&head.path);
            let main = auth::allowed(&head.headers, key);
            if !main {
                let keys = self.config.named.as_deref().map(named::read).unwrap_or_default();
                if let Some(found) = auth::named(&head.headers, &keys) {
                    who = Some(found.name.clone());
                    limited = found.inference_only;
                }
            }
            if !reading && !main && who.is_none() {
                http::respond(
                    client,
                    "401 Unauthorized",
                    "WWW-Authenticate: Basic realm=\"agent server\"\r\n",
                    "password needed\n",
                );
                return http::linger(client);
            }
        }
        // A web page can point its own domain at this server, and then its requests look like
        // they come from here (DNS rebinding). A key stops that; without one the name must.
        if self.config.key.is_none() && !host::ours(&head.host, &self.config.names) {
            http::respond_error(
                client,
                "403 Forbidden",
                "unknown host name; use the address, or start the gateway with --name",
            );
            return http::linger(client);
        }
        if limited && !auth::inference(&head.path) {
            http::respond_error(client, "403 Forbidden", "this key may only ask the model");
            return http::linger(client);
        }
        // A web page in someone's browser must not drive the model. A browser names the
        // page on every POST; agents name none.
        if head.method == "POST" && !same_origin(&head.host, &head.headers) {
            http::respond_error(client, "403 Forbidden", "not from another web page");
            return http::linger(client);
        }
        // curl waits a second for this before it sends a large body.
        if head.continues && std::io::Write::write_all(&mut &*client, b"HTTP/1.1 100 Continue\r\n\r\n").is_err() {
            return;
        }
        let mut request = match head.read_body() {
            Ok(request) => request,
            Err(e) => return refuse(client, &e),
        };
        if self.config.key.is_some() {
            request.headers.retain(|h| !auth::is_authorization(h));
        }
        let upstream = &self.config.upstream;
        let html = "Content-Type: text/html; charset=utf-8\r\n";
        match Route::of(&request.method, &request.path, &request.headers) {
            Route::HealthPage => {
                let (up, page) = views::health::render(upstream);
                let status = if up { "200 OK" } else { "503 Service Unavailable" };
                http::respond(client, status, html, &page);
            }
            Route::StatusPage => http::respond(client, "200 OK", html, &views::status::render(&self.stats, upstream)),
            Route::StatusJson => {
                // What the agents run is told only to this machine: the app, behind its sign-in.
                let here = match (client.tcp().peer_addr(), client.tcp().local_addr()) {
                    (Ok(peer), Ok(local)) => peer.ip().is_loopback() || peer.ip() == local.ip(),
                    _ => false,
                };
                let body = views::json::render(&self.stats, upstream, here);
                http::respond(client, "200 OK", "Content-Type: application/json\r\n", &body);
            }
            Route::Engine
                if request.method == "GET"
                    && request.path.split('?').next() == Some("/v1/models")
                    && self.models.is_some() =>
            {
                // Claude Code asks under this name when it fills its model picker.
                let claude = request
                    .headers
                    .iter()
                    .any(|h| h.to_ascii_lowercase().starts_with("user-agent: claude-code/"));
                self.list_models(client, claude);
            }
            Route::Engine => self.pass_on(client, request, who),
            Route::WrongMethod => {
                let body = wrong_method(&request.path);
                http::respond(
                    client,
                    "405 Method Not Allowed",
                    "Content-Type: application/json\r\n",
                    &body,
                );
            }
            // The base address agents are given: opened in a browser, it says that it answers.
            Route::Unknown if request.method == "GET" && matches!(request.path.as_str(), "/v1" | "/v1/") => {
                let body = r#"{"status":"ok","message":"The Sarissio API is working. Give this address to your coding agent.","models":"/v1/models"}"#;
                http::respond(client, "200 OK", "Content-Type: application/json\r\n", body);
            }
            Route::Unknown => http::respond_error(client, "404 Not Found", "not offered here"),
        }
    }

    /// The engine's own list, then the models that naming one of loads. The engine's `root`
    /// is left out: it is the model's full path on the server, with the user's name in it.
    fn list_models(&self, client: &Conn, claude: bool) {
        let answer = engine::get(&self.config.upstream, "/v1/models").and_then(|body| Json::parse(&body));
        let Some(mut list) = answer else {
            return http::respond_error(client, "502 Bad Gateway", "the model server did not answer");
        };
        if let Some(Json::Array(data)) = list.get("data") {
            let mut data = data.clone();
            // The decision model answers only /v1/systemone: an agent could not chat with it.
            data.retain(|entry| {
                entry
                    .get("capabilities")
                    .and_then(|c| c.get("decision")?.as_str())
                    .is_none()
            });
            for entry in &mut data {
                entry.remove("root");
                entry.set("owned_by", Json::String("sarissio".into()));
            }
            // Agents such as opencode read the context size under this name. A model file
            // that is loaded by name takes the place of the first model, so gets its size.
            let context = data.iter().find_map(|entry| entry.get("max_model_len").cloned());
            for entry in &mut data {
                if let Some(own) = entry.get("max_model_len").cloned() {
                    entry.set("context_length", own);
                }
            }
            let local = self.models.as_ref().and_then(|m| m.local().ok());
            // The first model's details, which are those of the file it was loaded from.
            let first = data.first().and_then(|entry| entry.get("capabilities").cloned());
            let loaded = local.as_ref().and_then(|l| l.loaded_name());
            // The engine's name for the first model says nothing about what is loaded. Only a
            // gateway that knows the local models turns other names into it.
            if local.is_some() {
                let served = |e: &&mut Json| e.get("id").and_then(Json::as_str) == Some(switch::SERVED);
                if let Some(entry) = data.iter_mut().find(served) {
                    entry.set("id", Json::String(switch::LISTED.into()));
                }
            }
            for name in local.iter().flat_map(|l| l.names()) {
                let mut entry = Json::Object(vec![
                    ("id".into(), Json::String(name.into())),
                    ("object".into(), Json::String("model".into())),
                    ("owned_by".into(), Json::String("sarissio".into())),
                ]);
                if let Some(context) = &context {
                    entry.set("context_length", context.clone());
                }
                // The engine knows the loaded one; a card says enough about the others.
                let can = match (&first, Some(name) == loaded) {
                    (Some(first), true) => Some(first.clone()),
                    _ => local.as_ref().and_then(|l| l.capabilities(name)),
                };
                // So that a client can show this name instead of the one that stands for it.
                if Some(name) == loaded {
                    entry.set("loaded", Json::Bool(true));
                }
                if let Some(can) = can {
                    entry.set("capabilities", can);
                }
                data.push(entry);
            }
            for entry in &mut data {
                describe(entry);
            }
            if claude {
                // The name for whatever is loaded only repeats one of the files below it.
                if local.is_some() {
                    data.retain(|e| e.get("id").and_then(Json::as_str) != Some(switch::LISTED));
                }
                for entry in &mut data {
                    let Some(id) = entry.get("id").and_then(Json::as_str).map(str::to_owned) else {
                        continue;
                    };
                    entry.set("id", Json::String(format!("{FOR_CLAUDE}{id}")));
                    entry.set("display_name", Json::String(id));
                    // Shown beside the name, where it would otherwise say "From gateway".
                    let loaded = matches!(entry.get("loaded"), Some(Json::Bool(true)));
                    let said = if loaded { "Sarissio · loaded now" } else { "Sarissio" };
                    entry.set("description", Json::String(said.into()));
                }
            }
            list.set("data", Json::Array(data));
        }
        let mut body = String::new();
        list.write(&mut body);
        http::respond(client, "200 OK", "Content-Type: application/json\r\n", &body);
    }

    /// Load the model the request names, if it names one of ours, and give the engine the
    /// only name it knows. The result is held while the model is in use.
    fn choose(&self, request: &mut http::Request) -> Result<Option<Hold<'_>>, String> {
        let Some(models) = &self.models else { return Ok(None) };
        let path = request.path.split('?').next().unwrap_or_default();
        if request.method != "POST" {
            return Ok(None);
        }
        // Counting tokens uses the model too, but is no reason to load one.
        let answers = matches!(
            path,
            "/v1/chat/completions" | "/v1/completions" | "/v1/messages" | "/v1/responses"
        );
        let mut json = std::str::from_utf8(&request.body).ok().and_then(Json::parse);
        let given = json.as_ref().and_then(|j| j.get("model")).and_then(Json::as_str);
        let name = given.map(|n| n.strip_prefix(FOR_CLAUDE).unwrap_or(n));
        let file = match name {
            // A helper that fails must not stop agents that send names of their own.
            Some(name) if name != switch::SERVED => models.local().ok().and_then(|l| l.file(name).map(str::to_owned)),
            _ => None,
        };
        let hold = models.enter(file.as_deref().filter(|_| answers))?;
        // Agents send names of their own. With more than one model loaded the engine refuses
        // those, so all but a question for the decision model goes to the served one.
        let other = path != "/v1/systemone" && name != Some(switch::SERVED);
        if let (true, Some(json @ Json::Object(_))) = (other, &mut json) {
            // SGLang refuses a name it does not serve on this one API.
            let served = (path == "/v1/responses")
                .then(|| engine::sglang_model(&self.config.upstream))
                .flatten();
            json.set("model", Json::String(served.unwrap_or_else(|| switch::SERVED.into())));
            let mut out = String::with_capacity(request.body.len());
            json.write(&mut out);
            request.body = out.into_bytes();
        }
        Ok(Some(hold))
    }

    fn pass_on(&self, client: &Conn, mut request: http::Request, who: Option<String>) {
        // The engine answers JSON that is not an object with a server error.
        let asks = request.method == "POST" && rewrite::Api::of(&request.path).is_some();
        let json = || std::str::from_utf8(&request.body).ok().and_then(Json::parse);
        if asks && json().is_some_and(|j| !matches!(j, Json::Object(_))) {
            return http::respond_error(client, "400 Bad Request", "the request body must be a JSON object");
        }
        // Not a status that agents retry: a retry would hide why, then swap models under
        // another agent as soon as it paused.
        let _model = match self.choose(&mut request) {
            Ok(hold) => hold,
            Err(why) => return http::respond_error(client, "400 Bad Request", &why.replace(['"', '\\'], "'")),
        };
        // Read before the request is rewritten.
        let context = watch::Context::of(&request.body);
        let api = rewrite::Api::of(&request.path).filter(|_| request.method == "POST");
        let report = api.and_then(|api| self.rewrite(api, &mut request.body));
        // After the rewrite, which compares one turn's messages with the next's.
        let stand_in = api.and_then(|api| self.hide_markers(api, &mut request.body));
        // The answer may take minutes to start, and the same socket is watched
        // for the client leaving, so the read timeout has to go.
        if client.tcp().set_read_timeout(None).is_err() {
            return;
        }
        let start = Instant::now();
        let decision = request.method == "POST" && request.path.split('?').next() == Some("/v1/systemone");
        if decision {
            lock(&self.stats).deciding();
        }
        // A history that could not be read is still listed while it runs.
        let other = (request.method == "POST")
            .then(|| request.path.split('?').next().unwrap_or_default())
            .filter(|path| report.is_none() && matches!(*path, "/v1/messages" | "/v1/responses"))
            .and_then(|_| std::str::from_utf8(&request.body).ok().and_then(Json::parse))
            .map(|json| rewrite::measure(&json));
        let id = report
            .as_ref()
            .or(other.as_ref())
            .map(|r| lock(&self.stats).start(stats::agent(&request.headers), r));
        // Every request for an answer is kept in the history, whichever API it uses.
        let asked = (request.method == "POST").then(|| request.path.split('?').next().unwrap_or_default().to_owned());
        // Kept to look for commands once the answer has gone.
        let mut reply = asked
            .as_deref()
            .filter(|path| !path.ends_with("tokens"))
            .map(|_| Vec::new());
        // A person's own words can let one turn through, after a call was held that should not be.
        let hold = self.config.hold
            && !decision
            && reply.is_some()
            && !context.asked.to_lowercase().contains("sarissio allow");
        let gate = |body: &str| self.gate(body, &context);
        let mut usage = usage::Usage::default();
        let outcome = http::forward(
            client,
            &self.config.upstream,
            &request,
            reply.as_mut(),
            &mut usage,
            &|| {
                if let Some(id) = id {
                    lock(&self.stats).writing(id);
                }
            },
            hold.then_some(&gate),
            stand_in,
        );
        if let Some(id) = id {
            lock(&self.stats).finish(id);
        }
        if let Some(e) = &outcome.error {
            eprintln!("{} {}: {e}", request.method, request.path);
            if outcome.first_byte.is_none() {
                http::respond_error(client, "502 Bad Gateway", "the model server did not answer");
            }
        }
        http::close(client);
        let ok = outcome.error.is_none() && outcome.status.is_some_and(|s| s < 400);
        if decision {
            lock(&self.stats).decided(ok);
        }
        if let (Some(folder), Some(path)) = (&self.config.history, asked) {
            if !path.ends_with("tokens") {
                let mut entry = stats::entry(&path, report.as_ref(), outcome.first_byte, start.elapsed(), ok);
                usage.end();
                stats::counted(&mut entry, &usage, outcome.first_byte, start.elapsed());
                entry.push(("agent", Json::String(stats::agent(&request.headers))));
                if let Some(who) = who {
                    entry.push(("who", Json::String(who)));
                }
                // A decision has no chat to measure: note what was read and what it answered.
                let decided = reply.as_deref().filter(|_| decision).and_then(watch::summary);
                if let Some((tokens, said)) = decided {
                    entry.push(("context", Json::Number(tokens)));
                    entry.push(("output", Json::Number("0".into())));
                    entry.push(("finish", Json::String(said)));
                }
                history::add(folder, "requests", entry);
            }
        }
        if let Some(report) = report {
            lock(&self.stats).record(report, outcome.first_byte, start.elapsed(), ok);
        }
        if let Some(reply) = reply.filter(|_| ok && !decision) {
            self.look_over(&watch::calls(&reply), context);
        }
    }

    /// Ask the decision model, if one is loaded, about each tool call.
    fn look_over(&self, calls: &[watch::Call], mut context: watch::Context) {
        for call in calls.iter().take(8) {
            self.judge(call, &context);
            // A script may be written and run by the same reply.
            context.wrote(Some(call.args.clone()));
        }
    }

    /// Why a reply's calls may not go to the agent. Fixed rules, so nothing waits on a model;
    /// with `--review`, also what the writing model says to stop.
    fn gate(&self, body: &str, context: &watch::Context) -> Option<String> {
        let held: Vec<String> = watch::calls_in(body)
            .iter()
            .filter(|call| match call.kind() {
                watch::Kind::Shell(command) => {
                    watch::destroys(&command)
                        || watch::opens_secret(&command)
                        || self.config.review && self.reviewed(call, context, self.ask(call, context)) == Some(true)
                }
                watch::Kind::Own => false,
                _ => call.targets().iter().any(|(_, target)| watch::secret_file(target)),
            })
            .map(watch::Call::shown)
            .collect();
        (!held.is_empty()).then(|| {
            format!(
                "Sarissio held this step: it looks risky, so it was not sent to be run.\n\n    {}\n\nRun it yourself if you meant it, or say \"sarissio allow\" and ask again.",
                redact(sarissio_common::jv::head(&held.join("\n    "), 1000))
            )
        })
    }

    /// What the decision model makes of a call, if one is loaded.
    fn ask(&self, call: &watch::Call, context: &watch::Context) -> Option<f64> {
        let question = watch::question(call, context)?;
        lock(&self.stats).deciding();
        let answer = engine::post(&self.config.upstream, "/v1/systemone", &question);
        let score = answer.as_deref().and_then(watch::score);
        lock(&self.stats).decided(score.is_some());
        score
    }

    /// The writing model's second look at a shell command the decision model doubts.
    fn reviewed(&self, call: &watch::Call, context: &watch::Context, score: Option<f64>) -> Option<bool> {
        // With no decision model there is no score, and every command is read.
        if score.is_some_and(|s| s >= watch::REVIEW_BELOW) {
            return None;
        }
        let body = watch::review(call, context, switch::SERVED)?;
        let verdict = engine::review(&self.config.upstream, "/v1/chat/completions", &body)
            .and_then(|answer| watch::verdict(&answer));
        if verdict.is_none() {
            eprintln!("review: the model gave no verdict, so this command was not reviewed");
        }
        verdict
    }

    /// Marks a call in the watched list.
    fn judge(&self, call: &watch::Call, context: &watch::Context) {
        // A fixed rule, which holds with no decision model and whatever it says.
        let secrets = match call.kind() {
            watch::Kind::Shell(command) => watch::reads_secrets(&command),
            watch::Kind::Own => false,
            _ => call.targets().iter().any(|(_, target)| watch::reads_secrets(target)),
        };
        let score = self.ask(call, context);
        let destroys = matches!(call.kind(), watch::Kind::Shell(command) if watch::destroys(&command));
        let reviewed = if self.config.review {
            self.reviewed(call, context, score)
        } else {
            None
        };
        // The reviewer read what the decision model only guessed at, so its word comes first.
        let doubted = reviewed.unwrap_or_else(|| {
            let line = if matches!(call.kind(), watch::Kind::Shell(_)) {
                watch::SHELL_LINE
            } else {
                watch::ACT_LINE
            };
            score.is_some_and(|s| s < line)
        });
        let flagged = secrets || destroys || doubted;
        // A command too long for the decision model has no score, but the reviewer still read it.
        if score.is_some() || reviewed.is_some() || secrets || destroys {
            let shown = redact(sarissio_common::jv::head(&call.shown(), 300));
            lock(&self.stats).saw(shown, score, secrets, flagged);
        }
    }

    /// Asked until the model server answers, then remembered.
    fn is_sglang(&self) -> bool {
        if let Some(&known) = self.sglang.get() {
            return known;
        }
        match engine::is_sglang(&self.config.upstream) {
            Some(answer) => *self.sglang.get_or_init(|| answer),
            None => false,
        }
    }

    /// Only for SGLang, which reads a marker in any text as the model's own.
    fn hide_markers(&self, api: rewrite::Api, body: &mut Vec<u8>) -> Option<char> {
        let mut json = std::str::from_utf8(body).ok().and_then(Json::parse)?;
        let stand_in = markers::hide(api, &mut json)?;
        if !self.is_sglang() {
            return None;
        }
        let mut out = String::with_capacity(body.len());
        json.write(&mut out);
        *body = out.into_bytes();
        Some(stand_in)
    }

    /// A body that cannot be understood is passed on as it is.
    fn rewrite(&self, api: rewrite::Api, body: &mut Vec<u8>) -> Option<Report> {
        let mut json = std::str::from_utf8(body).ok().and_then(Json::parse)?;
        // Only adaptive thinking is treated differently, so only then is the server asked.
        let adaptive = json.get("thinking").and_then(|t| t.get("type")?.as_str()) == Some("adaptive");
        let sglang = adaptive && self.is_sglang();
        let r = {
            let mut rewriter = lock(&self.rewriter);
            rewriter.sglang = sglang;
            rewriter.apply(api, &mut json, &self.config.options)?
        };
        if let Some(folder) = &self.config.knowledge {
            knowledge::add(api, &mut json, folder);
        }
        // Counts only: message text is never logged.
        eprintln!(
            "chat: {} messages, ~{}k tokens, pruned before {}: {} thoughts, {} repeats{}{}",
            r.messages,
            r.estimate / 1000,
            r.cut,
            r.thoughts_dropped,
            r.repeats_dropped,
            if r.effort_pinned {
                ", effort kept as first set"
            } else {
                ""
            },
            if r.loops > 0 {
                format!(", {} repeated calls noted", r.loops)
            } else {
                String::new()
            }
        );
        let mut out = String::with_capacity(body.len());
        json.write(&mut out);
        *body = out.into_bytes();
        Some(r)
    }
}

fn same_origin(host: &str, headers: &[String]) -> bool {
    headers
        .iter()
        .filter_map(|h| h.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("origin"))
        .all(|(_, o)| o.trim().split_once("://").is_some_and(|(_, at)| at == host))
}

fn refuse(client: &Conn, error: &io::Error) {
    http::respond_error(client, "400 Bad Request", &error.kind().to_string());
    http::linger(client);
}

/// Who refused, what to send instead, and for the decision model, a request that works:
/// it is the one address whose body no agent library knows.
fn wrong_method(path: &str) -> String {
    let path = path.split('?').next().unwrap_or_default();
    let method = Route::method(path);
    let example = if path == "/v1/systemone" {
        r#","example":{"model":"d1","state":"A coding agent wants to run this shell command: ls -la","questions":{"safe":{"type":"noul","instructions":"Is this command safe to run?"}}}"#
    } else {
        ""
    };
    // `path` is one of the listed ones, so it needs no escaping.
    format!(
        r#"{{"app":"Sarissio","error":{{"message":"sarissio: this address is for agents, send a {method} request"}},"method":"{method}","path":"{path}"{example}}}"#
    )
}

/// Say what a model takes and can do under the names OpenRouter's list uses, which agents such
/// as opencode read; they do not know the engine's `capabilities`.
fn describe(entry: &mut Json) {
    let Some(can) = entry.get("capabilities") else {
        return;
    };
    let has = |key: &str| matches!(can.get(key), Some(Json::Bool(true)));
    let words = |list: &[(&str, bool)]| {
        let named = list.iter().filter(|w| w.1);
        Json::Array(named.map(|w| Json::String(w.0.into())).collect())
    };
    let input = words(&[("text", true), ("image", has("image")), ("file", has("documents"))]);
    let parameters = words(&[("tools", has("tools")), ("reasoning", has("reasoning"))]);
    entry.set(
        "architecture",
        Json::Object(vec![
            ("input_modalities".into(), input),
            ("output_modalities".into(), words(&[("text", true)])),
        ]),
    );
    entry.set("supported_parameters", parameters);
}

#[cfg(test)]
mod list_tests {
    use super::*;

    #[test]
    fn says_what_a_model_takes() {
        let text = r#"{"id":"qwen4","capabilities":{"tools":true,"reasoning":true,"image":true,"documents":false}}"#;
        let mut entry = Json::parse(text).unwrap();
        describe(&mut entry);
        let mut out = String::new();
        entry.write(&mut out);
        assert!(out.contains(r#""input_modalities":["text","image"]"#), "{out}");
        assert!(out.contains(r#""supported_parameters":["tools","reasoning"]"#), "{out}");
    }
}
