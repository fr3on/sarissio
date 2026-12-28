//! `sarissio bench`: how fast a server reads a prompt and writes an answer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sarissio_common::tls::{
    self,
    rustls::{pki_types::ServerName, ClientConfig, ClientConnection, StreamOwned},
};

use crate::jv::{self, Json};

const USAGE: &str = "usage: sarissio bench [--server http[s]://address:port] [--compare http[s]://address:port]
                      [--prompts 30k,112k,202k] [--runs 3] [--agents 1] [--ca FILE]
  --compare  a second OpenAI-compatible server, such as llama-server, given the same prompts
  A server that asks for a key is given SARISSIO_API_KEY.";

/// Roughly how many tokens one made-up word and its number come to.
const TOKENS_PER_WORD: f64 = 3.9;
const WRITE: usize = 600;

trait Wire: Read + Write {}
impl<T: Read + Write> Wire for T {}

struct Server {
    /// host:port
    address: String,
    tls: Option<Arc<ClientConfig>>,
    key: Option<String>,
    model: String,
}

/// Puts a chunked reply back together as it arrives.
struct Body<R> {
    from: R,
    chunked: bool,
    left: usize,
}

impl<R: BufRead> Read for Body<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        // Some servers close TLS without saying goodbye. A cut answer is still caught: it
        // lacks its token counts, or its list does not parse.
        match self.piece(buffer) {
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(0),
            done => done,
        }
    }
}

impl<R: BufRead> Body<R> {
    fn piece(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if !self.chunked {
            return self.from.read(buffer);
        }
        while self.left == 0 {
            let mut line = String::new();
            if self.from.read_line(&mut line)? == 0 {
                return Ok(0);
            }
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let size = line.split(';').next().unwrap_or("");
            self.left = usize::from_str_radix(size, 16).map_err(std::io::Error::other)?;
            if self.left == 0 {
                return Ok(0);
            }
        }
        let most = buffer.len().min(self.left);
        let read = self.from.read(&mut buffer[..most])?;
        self.left -= read;
        Ok(read)
    }
}

impl Server {
    fn request(&self, method: &str, path: &str, body: &str) -> Result<Box<dyn BufRead>, String> {
        let address = &self.address;
        let cannot = |e: std::io::Error| format!("Cannot reach {address}: {e}");
        // A server that is not there should be said so in seconds, not minutes.
        let mut stream = Err(std::io::Error::other("no such address"));
        for found in address.to_socket_addrs().map_err(cannot)? {
            stream = TcpStream::connect_timeout(&found, Duration::from_secs(5));
            if stream.is_ok() {
                break;
            }
        }
        let stream = stream.map_err(cannot)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(600)))
            .map_err(cannot)?;
        let mut stream: Box<dyn Wire> = match &self.tls {
            None => Box::new(stream),
            Some(config) => {
                let host = address.rsplit_once(':').map_or(address.as_str(), |(host, _)| host);
                let name = ServerName::try_from(host.trim_matches(['[', ']']).to_owned()).map_err(|e| e.to_string())?;
                let tls = ClientConnection::new(config.clone(), name).map_err(|e| e.to_string())?;
                Box::new(StreamOwned::new(tls, stream))
            }
        };
        let key = self
            .key
            .as_ref()
            .map_or_else(String::new, |key| format!("Authorization: Bearer {key}\r\n"));
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\n{key}Content-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .and_then(|()| stream.flush())
        .map_err(cannot)?;
        let mut from = BufReader::new(stream);
        let mut status = String::new();
        from.read_line(&mut status).map_err(cannot)?;
        let mut chunked = false;
        loop {
            let mut line = String::new();
            if from.read_line(&mut line).map_err(cannot)? == 0 || line.trim().is_empty() {
                break;
            }
            let line = line.to_ascii_lowercase();
            chunked |= line.starts_with("transfer-encoding:") && line.contains("chunked");
        }
        if status.split_whitespace().nth(1) != Some("200") {
            return Err(format!("{address} said: {}", status.trim()));
        }
        Ok(Box::new(BufReader::new(Body { from, chunked, left: 0 })))
    }

    /// The loaded model, or the first the server lists.
    fn first_model(&self) -> Result<String, String> {
        let mut said = String::new();
        self.request("GET", "/v1/models", "")?
            .take(1 << 20)
            .read_to_string(&mut said)
            .map_err(|e| e.to_string())?;
        let said = Json::parse(&said).ok_or("the list of models was not understood")?;
        let data = jv::list(&said, "data");
        // A gateway says which model is loaded. Without that, the first is the safe one: there
        // it stands for whatever is loaded, where another name could load a different model.
        let loaded = data.iter().find(|m| matches!(m.get("loaded"), Some(Json::Bool(true))));
        let first = loaded.or(data.first()).map(|m| jv::text(m, "id").to_owned());
        first
            .filter(|id| !id.is_empty())
            .ok_or(format!("{} serves no model", self.address))
    }

    /// One streamed answer, timed.
    fn ask(&self, prompt: &str, most: usize) -> Result<Answer, String> {
        let body = jv::out(&jv::obj([
            ("model", jv::s(self.model.clone())),
            ("stream", Json::Bool(true)),
            ("stream_options", jv::obj([("include_usage", Json::Bool(true))])),
            ("max_tokens", jv::n(most)),
            (
                "messages",
                Json::Array(vec![jv::obj([("role", jv::s("user")), ("content", jv::s(prompt))])]),
            ),
        ]));
        let start = Instant::now();
        let reply = self.request("POST", "/v1/chat/completions", &body)?;
        let mut answer = Answer::default();
        for line in reply.lines() {
            let line = line.map_err(|e| format!("{}: {e}", self.address))?;
            let Some(data) = line.strip_prefix("data: ") else {
                continue;
            };
            if data == "[DONE]" {
                break;
            }
            let Some(chunk) = Json::parse(data) else { continue };
            if let Some(usage) = chunk.get("usage") {
                let number = |key| usage.get(key).map_or(0.0, |v| jv::out(v).parse().unwrap_or(0.0));
                if number("prompt_tokens") > 0.0 {
                    answer.prompt = number("prompt_tokens");
                    answer.output = number("completion_tokens");
                }
            }
            let wrote = jv::list(&chunk, "choices").iter().any(|choice| {
                choice.get("delta").is_some_and(|delta| {
                    ["content", "reasoning_content", "reasoning"]
                        .iter()
                        .any(|key| !jv::text(delta, key).is_empty())
                })
            });
            if wrote {
                let now = start.elapsed().as_secs_f64();
                answer.first.get_or_insert(now);
                answer.last = now;
            }
        }
        match (answer.first, answer.prompt > 0.0) {
            (Some(_), true) => Ok(answer),
            _ => Err(format!("{} sent no answer with its token counts", self.address)),
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Answer {
    /// Seconds after asking.
    first: Option<f64>,
    last: f64,
    prompt: f64,
    output: f64,
}

/// New text every time, so that nothing is answered from a cache.
fn prompt(words: usize, seed: u64) -> String {
    const WORDS: [&str; 16] = [
        "server", "cache", "token", "engine", "slot", "queue", "kernel", "memory", "thread", "request", "branch",
        "commit", "parser", "buffer", "stream", "index",
    ];
    let mut state = seed | 1;
    let mut text = format!("Note {seed}.\n");
    for _ in 0..words {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        text.push_str(WORDS[(state % 16) as usize]);
        text.push_str(&((state >> 8) % 1000).to_string());
        text.push(' ');
    }
    text.push_str("\nReply with the word ok.");
    text
}

/// "30k,112k" or "500" as token counts.
fn sizes(said: &str) -> Result<Vec<usize>, String> {
    said.split(',')
        .map(|one| {
            let (number, times) = one.trim().strip_suffix('k').map_or((one.trim(), 1), |n| (n, 1000));
            match number.parse::<usize>() {
                Ok(n) if n > 0 && n <= 2_000_000 / times => Ok(n * times),
                _ => Err(format!("not a prompt size: {one}")),
            }
        })
        .collect()
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    match values.len() % 2 {
        0 => (values[middle - 1] + values[middle]) / 2.0,
        _ => values[middle],
    }
}

/// What one server did: a name and unit for each figure, in the order printed.
fn measure(
    server: &Server,
    prompts: &[usize],
    runs: usize,
    agents: usize,
    seed: u64,
) -> Result<Vec<(String, f64)>, String> {
    server.ask(&prompt(8, seed), 16)?;
    let mut figures = Vec::new();
    for &size in prompts {
        let (mut first, mut rate, mut again, mut tokens) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for run in 0..runs {
            eprintln!("  {}: reading {size} tokens, run {} of {runs}", server.address, run + 1);
            let text = prompt((size as f64 / TOKENS_PER_WORD) as usize, seed + (size + run) as u64);
            let cold = server.ask(&text, 16)?;
            let wait = cold.first.unwrap_or_default().max(0.001);
            first.push(wait);
            rate.push(cold.prompt / wait);
            tokens.push(cold.prompt);
            again.push(server.ask(&text, 16)?.first.unwrap_or_default());
        }
        let name = format!("{:.0} token prompt", median(tokens));
        figures.push((format!("{name}: first token, s"), median(first)));
        figures.push((format!("{name}: read, tokens/s"), median(rate)));
        figures.push((format!("{name}: asked again, s"), median(again)));
    }
    let (mut each, mut total) = (Vec::new(), Vec::new());
    for run in 0..runs {
        eprintln!("  {}: writing, run {} of {runs}", server.address, run + 1);
        let start = Instant::now();
        let answers = std::thread::scope(|scope| {
            let asking: Vec<_> = (0..agents)
                .map(|agent| {
                    scope.spawn(move || {
                        let task = format!(
                            "Run {seed}-{run}-{agent}. Write a long, detailed tutorial on a parser in Rust, with code."
                        );
                        server.ask(&task, WRITE)
                    })
                })
                .collect();
            asking
                .into_iter()
                .map(|one| one.join().unwrap_or_else(|_| Err("a request stopped".into())))
                .collect::<Result<Vec<_>, _>>()
        })?;
        let span = start.elapsed().as_secs_f64();
        total.push(answers.iter().map(|a| a.output).sum::<f64>() / span);
        for a in &answers {
            let took = a.last - a.first.unwrap_or_default();
            if took > 0.0 && a.output > 1.0 {
                each.push((a.output - 1.0) / took);
            }
        }
    }
    if !each.is_empty() {
        figures.push(("write, tokens/s".into(), median(each)));
    }
    if agents > 1 {
        figures.push((format!("{agents} agents together, tokens/s"), median(total)));
    }
    Ok(figures)
}

/// Where an installed gateway listens, from its settings file; this computer otherwise.
fn here(settings: &str) -> String {
    let listen = settings
        .lines()
        .find_map(|line| line.strip_prefix("LISTEN="))
        .map(str::trim);
    let listen = listen.filter(|l| !l.is_empty()).unwrap_or("127.0.0.1:25601");
    format!("http://{}", listen.replacen("0.0.0.0:", "127.0.0.1:", 1))
}

/// The server at `url`, with the certificate it is checked against when it speaks HTTPS.
fn server(url: &str, ca: Option<&str>) -> Result<Server, String> {
    with_key(url, ca, std::env::var("SARISSIO_API_KEY").ok()).map(|found| found.0)
}

/// What an agent needs to be pointed at a server.
pub(crate) struct Found {
    pub url: String,
    /// The certificate it is checked against, when it speaks HTTPS.
    pub ca: Option<PathBuf>,
    /// The first model it lists.
    pub model: String,
}

/// A page of the server, such as its status.
pub(crate) fn read(url: &str, ca: Option<&Path>, key: Option<&str>, path: &str) -> Result<String, String> {
    let (server, _) = with_key(url, ca.and_then(Path::to_str), key.map(str::to_owned))?;
    let mut said = String::new();
    server
        .request("GET", path, "")?
        .take(1 << 20)
        .read_to_string(&mut said)
        .map_err(|e| e.to_string())?;
    Ok(said)
}

/// The server at `url`, or the one installed on this computer. It must answer.
pub(crate) fn find(url: Option<&str>, ca: Option<&str>, key: Option<&str>) -> Result<Found, String> {
    let key = key.map(str::to_owned);
    let ask = |url: &str| {
        let (server, ca) = with_key(url, ca, key.clone())?;
        let scheme = if ca.is_some() { "https" } else { "http" };
        Ok(Found {
            url: format!("{scheme}://{}", server.address),
            ca,
            model: server.model,
        })
    };
    if let Some(url) = url {
        return ask(url);
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let settings = std::fs::read_to_string(home.join(".config/sarissio/sarissio-gateway.env")).unwrap_or_default();
    let plain = here(&settings);
    // HTTPS first, so that a key is not sent in the clear to a server that has it.
    ask(&plain.replacen("http://", "https://", 1)).or_else(|_| ask(&plain))
}

fn with_key(url: &str, ca: Option<&str>, key: Option<String>) -> Result<(Server, Option<PathBuf>), String> {
    let secure = url.starts_with("https://");
    let address = url
        .strip_prefix(if secure { "https://" } else { "http://" })
        .unwrap_or(url)
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .to_owned();
    if !address.contains(':') || !address.chars().all(|c| c.is_alphanumeric() || ".-_:[]".contains(c)) {
        return Err(format!("not an address and port: {url}"));
    }
    let mut trusted = None;
    let tls = if secure {
        // On the server itself, its own authority; elsewhere, the downloaded one.
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let file = ca.map(PathBuf::from).unwrap_or_else(|| {
            [
                tls::folder().join("ca.pem"),
                home.join(".local/share/sarissio/ca.pem"),
                home.join("Downloads/sarissio-ca.pem"),
            ]
            .into_iter()
            .find(|f| f.is_file())
            .unwrap_or_else(|| home.join("Downloads/sarissio-ca.pem"))
        });
        let config = tls::client(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        trusted = Some(file);
        Some(config)
    } else {
        None
    };
    let key = key
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty() && !k.contains(['\r', '\n']));
    let mut server = Server {
        address,
        tls,
        key,
        model: String::new(),
    };
    server.model = server.first_model()?;
    Ok((server, trusted))
}

pub fn run(args: &[String]) -> Result<(), String> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let settings = std::fs::read_to_string(home.join(".config/sarissio/sarissio-gateway.env")).unwrap_or_default();
    let (mut ours, mut theirs, mut ca) = (here(&settings), None, None);
    let (mut prompts, mut runs, mut agents) = (sizes("30k,112k,202k")?, 3, 1);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or(format!("{arg} needs a value"));
        let count = |said: String, most: usize| match said.parse::<usize>() {
            Ok(n) if (1..=most).contains(&n) => Ok(n),
            _ => Err(format!("{arg}: a number from 1 to {most}")),
        };
        match arg.as_str() {
            "--server" => ours = value()?,
            "--compare" => theirs = Some(value()?),
            "--ca" => ca = Some(value()?),
            "--prompts" => prompts = sizes(&value()?)?,
            "--runs" => runs = count(value()?, 20)?,
            "--agents" => agents = count(value()?, 128)?,
            _ => return Err(USAGE.into()),
        }
    }
    let mut servers = vec![server(&ours, ca.as_deref())?];
    if let Some(theirs) = theirs {
        servers.push(server(&theirs, ca.as_deref())?);
    }
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |t| t.as_secs());
    let results = servers
        .iter()
        .map(|s| measure(s, &prompts, runs, agents, seed))
        .collect::<Result<Vec<_>, _>>()?;
    println!();
    for s in &servers {
        println!("{}  {}", s.address, s.model.replace(char::is_control, " "));
    }
    println!("Medians of {runs} runs.\n");
    let heads: String = servers.iter().map(|s| format!("{:>22}", s.address)).collect();
    println!("{:<44}{heads}", "");
    // Two servers count a prompt almost alike; the first one's names stand for both.
    for (row, (name, _)) in results[0].iter().enumerate() {
        let values: String = results
            .iter()
            .map(|r| r.get(row).map_or_else(String::new, |(_, v)| format!("{v:>22.2}")))
            .collect();
        println!("{name:<44}{values}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_prompt_sizes() {
        assert_eq!(sizes("30k, 500").unwrap(), [30_000, 500]);
        assert!(sizes("0").is_err() && sizes("x").is_err() && sizes("9000000k").is_err());
    }

    #[test]
    fn puts_chunks_together() {
        let sent = "4\r\ndata\r\n3;x=1\r\n: a\r\n0\r\n\r\n";
        let mut said = String::new();
        let mut body = Body {
            from: sent.as_bytes(),
            chunked: true,
            left: 0,
        };
        body.read_to_string(&mut said).unwrap();
        assert_eq!(said, "data: a");
    }

    #[test]
    fn finds_the_gateway_of_this_computer() {
        assert_eq!(here(""), "http://127.0.0.1:25601");
        assert_eq!(here("A=1\nLISTEN=10.0.0.5:25601\n"), "http://10.0.0.5:25601");
        assert_eq!(here("LISTEN=0.0.0.0:25601"), "http://127.0.0.1:25601");
    }

    #[test]
    fn takes_the_middle() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(vec![4.0, 1.0]), 2.5);
    }
}
