//! Sarissio: the web app, the sync agent and the history search tool for coding agents.
pub mod app;
pub mod auth;
pub mod bench;
pub mod claude;
pub mod errors;
pub mod history;
pub mod home;
mod knowledge;
pub mod mcp;
pub mod open;
pub mod pull;
pub mod ui;
pub mod update;
pub use sarissio_common::redact;
pub use sarissio_common::{jv, sqlite};
pub mod studio;
pub mod sync;
