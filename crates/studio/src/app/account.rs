//! Setting up, signing in and out.

use std::net::IpAddr;

use super::files::downloads;
use super::App;
use crate::auth::LASTS;
use crate::jv::{self, text, Json};

impl App {
    pub(crate) fn account(
        &self,
        path: &str,
        body: &Json,
        session: &str,
        from: IpAddr,
        agent: &str,
    ) -> Option<Result<(Json, Option<String>), String>> {
        let cookie = |token: &str, age: Option<u64>| {
            let age = age.map_or_else(String::new, |a| format!("; Max-Age={a}"));
            Some(format!(
                "Set-Cookie: sarissio={token}; HttpOnly; SameSite=Strict; Path=/{age}\r\n"
            ))
        };
        let keep = !matches!(body.get("remember"), Some(Json::Bool(false)));
        let began = |token: String| {
            self.auth.note(&token, agent, from);
            (jv::obj([]), cookie(&token, keep.then_some(LASTS.as_secs())))
        };
        Some(match path {
            "/api/session" => self.auth.name().map(|name| {
                let signed_in = self.auth.signed_in(session);
                let state = jv::obj([
                    ("server", Json::Bool(self.server)),
                    ("has_account", Json::Bool(name.is_some())),
                    ("signed_in", Json::Bool(signed_in)),
                    // Who it is, only to someone signed in.
                    ("account", name.clone().filter(|_| signed_in).map_or(Json::Null, jv::s)),
                    ("set_up", Json::Bool(self.auth.set_up())),
                    ("ssh", jv::s(if signed_in { self.ssh.clone() } else { String::new() })),
                    (
                        "downloads",
                        Json::Array(if signed_in {
                            downloads().into_iter().map(|d| jv::s(d.0)).collect()
                        } else {
                            Vec::new()
                        }),
                    ),
                    (
                        "code_file",
                        if name.is_some() {
                            Json::Null
                        } else {
                            jv::s(self.auth.code_file().display().to_string())
                        },
                    ),
                ]);
                (state, None)
            }),
            "/api/setup" => self
                .auth
                .create(from, text(body, "name"), text(body, "password"), text(body, "code"))
                .map(began),
            "/api/login" => self
                .auth
                .sign_in(from, text(body, "name"), text(body, "password"))
                .map(began),
            "/api/logout" => {
                self.auth.end(session);
                Ok((jv::obj([]), cookie("", Some(0))))
            }
            // Checked again here: these read and change the account itself.
            "/api/profile" if self.auth.signed_in(session) => {
                self.profile(body, session, from).map(|json| (json, None))
            }
            _ => return None,
        })
    }

    fn profile(&self, body: &Json, session: &str, from: IpAddr) -> Result<Json, String> {
        match text(body, "do") {
            "save" => self.auth.set_profile(text(body, "display"), text(body, "email"))?,
            "password" => self
                .auth
                .change_password(from, session, text(body, "current"), text(body, "new"))?,
            "revoke" if !text(body, "id").is_empty() => self.auth.end_others(session, text(body, "id")),
            "others" => self.auth.end_others(session, ""),
            _ => {}
        }
        let (display, email) = self.auth.profile()?;
        let devices = self.auth.devices(session).into_iter().map(|d| {
            jv::obj([
                ("id", jv::s(d.id)),
                ("agent", jv::s(d.agent)),
                ("from", jv::s(d.from)),
                ("since", jv::n(d.since)),
                ("seen", jv::n(d.seen)),
                ("current", Json::Bool(d.current)),
            ])
        });
        Ok(jv::obj([
            ("username", jv::s(self.auth.name()?.unwrap_or_default())),
            ("display", jv::s(display)),
            ("email", jv::s(email)),
            ("devices", Json::Array(devices.collect())),
        ]))
    }
}
