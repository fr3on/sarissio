//! Run on the server, by the desktop app over SSH: state, start/stop, settings, logs.
//!
//! usage: sarissio-control ACTION   (arguments as JSON on stdin; the answer is JSON on stdout)
//! Only the actions and values listed in `command` are possible.

mod apply;
mod arch;
mod boot;
mod certificate;
mod client;
mod engine;
mod engines;
mod fit;
mod hardware;
mod hub;
mod keys;
mod note;
mod past;
mod paths;
mod services;
mod settings;
mod sglang;
mod status;
mod system;
mod token;
mod update;

use std::env;
use std::io::Read;

use sarissio_common::install::{ENGINE_UNIT, GATEWAY_UNIT};
use sarissio_common::json::Json;
use sarissio_common::jv::{obj, s};

use paths::Paths;

/// The names the studio uses for the two services, and their units.
const UNITS: [(&str, &str); 2] = [("engine", ENGINE_UNIT), ("gateway", GATEWAY_UNIT)];

type Result<T> = std::result::Result<T, String>;

type Command = fn(&Paths, &Json) -> Result<Json>;

/// Every action there is.
fn command(action: &str) -> Option<Command> {
    Some(match action {
        "status" => |paths, _| status::status(paths),
        "control" => services::control,
        "boot" => |_, args| services::boot(args),
        "apply" => apply::apply,
        "models" => |paths, _| status::model_files(paths),
        "logs" => |_, args| services::logs(args),
        "config" => |paths, _| status::config(paths),
        "key" => |paths, _| keys::key(paths),
        "keys" => keys::keys,
        "hardware" => |_, _| hardware::hardware(),
        "token" => token::token,
        "history" => past::past,
        "update" => update::update,
        "engines" => engines::engines,
        "hub" => hub::hub,
        _ => return None,
    })
}

fn main() {
    let action = env::args().nth(1).unwrap_or_default();
    let mut input = String::new();
    let _ = std::io::stdin().take(1 << 20).read_to_string(&mut input);
    let paths = Paths::new();
    let args = Json::parse(if input.trim().is_empty() { "{}" } else { &input });
    let result = match (&args, command(&action)) {
        (None, _) => Err("bad arguments".to_owned()),
        (_, None) => Err("unknown action".to_owned()),
        (Some(args), Some(command)) => command(&paths, args),
    };
    let result = result.unwrap_or_else(|e| obj([("error", s(e))])); // the app shows it
    note::note(&paths, &action, &args.unwrap_or(Json::Null), &result);
    let mut out = String::new();
    result.write(&mut out);
    println!("{out}");
}
