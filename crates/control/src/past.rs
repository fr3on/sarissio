//! `history`: what was recorded, for the charts and lists.

use sarissio_common::history;
use sarissio_common::json::Json;
use sarissio_common::jv::{n, obj};
use sarissio_common::sqlite::Value;

use crate::engine::engine_stats;
use crate::paths::Paths;
use crate::Result;

pub fn number_in(entry: &Json, key: &str) -> Option<f64> {
    match entry.get(key) {
        Some(Json::Number(n)) => n.parse().ok(),
        _ => None,
    }
}

/// Tokens of the last `minutes` by API key and agent, in quarter hours, so that the page can
/// add them into hours or days of its own time zone. Only requests the engine counted.
fn ledger(paths: &Paths, minutes: u64) -> Result<Json> {
    let db = history::open(&paths.history)?;
    let since = history::now().saturating_sub(minutes * 60);
    let rows = history::rows(
        &db,
        "SELECT json_object('t', at / 900 * 900, 'who', who, 'agent', agent, 'requests', count(*),
           'read', coalesce(sum(context), 0), 'cached', coalesce(sum(cached), 0), 'written', sum(output))
         FROM requests WHERE at >= ?1 AND output IS NOT NULL GROUP BY at / 900, who, agent ORDER BY at / 900",
        &[Value::Int(since as i64)],
    )?;
    Ok(obj([("rows", Json::Array(rows))]))
}

/// What was recorded in the last `minutes` (0: everything): the charts in at most 300 steps,
/// the latest requests and events, and how many requests there were.
pub fn past(paths: &Paths, args: &Json) -> Result<Json> {
    if let Some(minutes) = number_in(args, "ledger") {
        return ledger(paths, minutes.max(0.0) as u64);
    }
    const STEPS: u64 = 300;
    let minutes = number_in(args, "minutes").unwrap_or(1440.0).max(0.0) as u64;
    let since = if minutes == 0 {
        0
    } else {
        history::now().saturating_sub(minutes * 60)
    };
    let db = history::open(&paths.history)?;
    let from = Value::Int(since as i64);
    // The steps cover what was recorded, not the whole range, so a young history is not squashed.
    let first = db
        .query("SELECT min(at) FROM (SELECT min(at) AS at FROM samples WHERE at >= ?1 UNION ALL SELECT min(at) FROM requests WHERE at >= ?1)", &[Value::Int(since as i64)])?
        .first()
        .map_or(0, |r| r.int(0) as u64);
    let start = if first == 0 { history::now() } else { first };
    let step = Value::Int((history::now().saturating_sub(start) / STEPS).max(10) as i64);
    let fits = match engine_stats(paths).as_ref().and_then(|s| s.get("kv_tokens_total")) {
        Some(Json::Number(n)) => n.parse().unwrap_or(i64::MAX),
        _ => i64::MAX,
    };
    // The card and the context come from the samples; the speeds from the requests
    // themselves, so they also cover the time before sampling began. No value, no point.
    let samples = history::rows(
        &db,
        "SELECT json_object('at', min(at), 'busy', round(avg(busy), 1), 'speed', round(avg(speed), 1),
           'read', round(avg(\"read\"), 1), 'context', round(max(context), 1), 'watts', round(avg(watts), 1))
         FROM (
           SELECT at, watts, busy, NULL AS speed, NULL AS \"read\", 100.0 * used / min(pool, ?3) AS context FROM samples WHERE at >= ?1
           UNION ALL
           SELECT at, NULL, NULL, iif(output >= 16, speed, NULL), iif(first > 0 AND context - cached >= 256, (context - cached) / first, NULL), NULL
           FROM requests WHERE at >= ?1
         ) GROUP BY at / ?2 ORDER BY at / ?2",
        // Rows kept before this was known hold the whole range a paged cache gives.
        &[from, step, Value::Int(fits)],
    )?;
    let from = || Value::Int(since as i64);
    let requests = history::rows(
        &db,
        "SELECT json_object('t', at, 'path', path, 'ok', json(iif(ok, 'true', 'false')), 'first', iif(typeof(first) = 'text', NULL, first), 'total', iif(typeof(total) = 'text', NULL, total),
           'messages', messages, 'context', context, 'thoughts', thoughts, 'repeats', repeats,
           'id', engine_id, 'tools', tools, 'cached', cached, 'output', output, 'reasoning', reasoning, 'speed', iif(typeof(speed) = 'text', NULL, speed), 'finish', finish, 'agent', agent, 'who', who)
         FROM requests WHERE at >= ?1 ORDER BY at DESC, rowid DESC LIMIT 500",
        &[from()],
    )?;
    let events = history::rows(
        &db,
        "SELECT json_object('t', at, 'what', what, 'outcome', outcome)
         FROM events WHERE at >= ?1 ORDER BY at DESC, rowid DESC LIMIT 200",
        &[from()],
    )?;
    let counts = db.query(
        "SELECT count(*), coalesce(sum(NOT ok), 0) FROM requests WHERE at >= ?1",
        &[from()],
    )?;
    let count = |i| n(counts.first().map_or(0, |r| r.int(i)));
    // Energy of the last day: each minute's mean draw, added up. Minutes not recorded count nothing.
    let day = Value::Int(history::now().saturating_sub(24 * 3600) as i64);
    let energy = db.query(
        "SELECT CAST(round(coalesce(sum(w), 0) / 60.0) AS INTEGER) FROM (SELECT avg(watts) AS w FROM samples WHERE at >= ?1 AND watts IS NOT NULL GROUP BY at / 60)",
        &[day],
    )?;
    // Totals of the last 30 days, over every request and not only those listed.
    let month = history::rows(
        &db,
        "SELECT json_object('requests', count(*), 'failed', coalesce(sum(NOT ok), 0),
           'read', coalesce(sum(iif(output IS NULL, 0, context)), 0), 'written', coalesce(sum(output), 0),
           'cached', coalesce(sum(iif(output IS NULL, 0, cached)), 0))
         FROM requests WHERE at >= ?1",
        &[Value::Int(history::now().saturating_sub(30 * 24 * 3600) as i64)],
    )?;
    Ok(obj([
        ("energy_wh", n(energy.first().map_or(0, |r| r.int(0)))),
        ("month", month.into_iter().next().unwrap_or(Json::Null)),
        ("samples", Json::Array(samples)),
        ("requests", Json::Array(requests)),
        ("events", Json::Array(events)),
        ("total", count(0)),
        ("failed", count(1)),
    ]))
}
