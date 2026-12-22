//! The web app: server state, history and past chats. `app` runs it on your computer;
//! `serve` runs it on the server. Both are behind a username and password: every request
//! passes the checks in `server`, which lets through only the page itself and the sign-in
//! calls until there is a session.

mod account;
mod commands;
mod files;
mod jobs;
mod pool;
mod reply;
mod routes;
mod server;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};

use crate::auth::Auth;
use crate::history::History;
use crate::studio::Remote;
use jobs::{Job, Queue};

pub use commands::{reset_account, run, serve, sync_admin};

pub(crate) const NAME: &str = "Sarissio"; // the one place to rename it

pub(crate) struct App {
    pub(crate) queue: Arc<Mutex<Queue>>,
    /// user@server, when the app runs on another computer.
    pub(crate) ssh: String,
    pub(crate) history: History,
    pub(crate) remote: Option<Arc<Remote>>,
    pub(crate) token: String, // only our own page knows it
    pub(crate) hosts: Vec<String>,
    pub(crate) auth: Auth,
    pub(crate) server: bool,
    pub(crate) job: Arc<Mutex<Job>>,
}
