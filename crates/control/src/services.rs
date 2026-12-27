//! `control`, `boot` and `logs`: the two services.

use sarissio_common::install::{ENGINE_UNIT, GATEWAY_UNIT};
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj, s};

use crate::apply::apply_lock;
use crate::engine::busy;
use crate::paths::Paths;
use crate::system::{run, systemctl};
use crate::{Result, UNITS};

const EARLIER: [(&str, &str); 2] = [(ENGINE_UNIT, "agent-radiance"), (GATEWAY_UNIT, "agent-proxy")];

pub fn unit(args: &Json) -> Result<&'static str> {
    let name = args.get("service").and_then(Json::as_str).unwrap_or("");
    UNITS
        .iter()
        .find(|u| u.0 == name)
        .map(|u| u.1)
        .ok_or("unknown service".into())
}

/// Start, stop or restart one service; refuses to cut requests unless forced.
pub fn control(paths: &Paths, args: &Json) -> Result<Json> {
    if crate::settings::external(paths) {
        return Err("This server's model engine is not managed by Sarissio.".into());
    }
    let unit = unit(args)?;
    let verb = args.get("verb").and_then(Json::as_str).unwrap_or("");
    if !["start", "stop", "restart"].contains(&verb) {
        return Err("unknown action".into());
    }
    if verb != "start" && args.get("force") != Some(&Json::Bool(true)) && busy(paths) > 0 {
        return Ok(obj([("busy", n(busy(paths)))]));
    }
    if apply_lock(paths)?.try_lock().is_err() {
        return Err("Settings are being applied. Wait for that to finish.".into());
    }
    systemctl(&["--no-block", verb, unit])?;
    Ok(obj([]))
}

pub fn boot(args: &Json) -> Result<Json> {
    let verb = if args.get("on") == Some(&Json::Bool(true)) {
        "enable"
    } else {
        "disable"
    };
    systemctl(&[verb, ENGINE_UNIT, GATEWAY_UNIT])?;
    Ok(obj([]))
}

pub fn logs(args: &Json) -> Result<Json> {
    let unit = unit(args)?;
    let mut command = vec!["--user", "-u", unit, "-n", "1000", "--no-pager", "-o", "short"];
    // What was logged under the services' earlier names is still the same service's log.
    if let Some(earlier) = EARLIER.iter().find(|e| e.0 == unit) {
        command.extend(["-u", earlier.1]);
    }
    let text = run("journalctl", &command)?;
    Ok(obj([("lines", Json::Array(text.lines().map(s).collect()))]))
}
