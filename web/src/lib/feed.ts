import type { Past } from "./past"
import { zone } from "./prefs"
import type { Status } from "./studio"

export type Item = { t: number; text: string; title: string; tone: string; flagged: boolean; score?: string }

export const clock = (seconds: number) => new Date(seconds * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false, timeZone: zone() })

const mib = (bytes: number) => `${bytes} MiB`
const SETTING: Record<string, (v: unknown) => string> = {
  seqs: (v) => `Agents at once set to ${v}`,
  share: (v) => (v ? `GPU memory share set to ${v}%` : "GPU memory share set to automatic"),
  tp: (v) => `Cards for the model set to ${v}`,
  context: (v) => `Largest request set to ${Math.round(Number(v) / 1024)}k`,
  cache: (v) => `Cache precision set to ${v}`,
  guess: (v) => (v === 0 ? "Guess-ahead turned off" : `Guess-ahead set to ${v}`),
  threshold: (v) => `Cleanup set to ${Math.round(Number(v) * 100)}%`,
  headroom: (v) => `Memory left free set to ${mib(Number(v))}`,
  model: (v) => `Model changed to ${String(v).replace(/\.rad$/, "")}`,
  second: (v) => (v ? `${v} added to the mix` : "Decision model removed from the mix"),
  listen: (v) => `Listen address set to ${v}`,
  timeout: (v) => `Request timeout set to ${v}s`,
  keepalive: (v) => `Heartbeat set to ${v}s`,
  auth: (v) => `API key turned ${v ? "on" : "off"}`,
  https: (v) => `HTTPS turned ${v ? "on" : "off"}`,
  spare: (v) => (v === true || v === "true" ? "Room for chats: spare memory used" : "Room for chats: one full chat"),
  room: (v) => (Number(v) ? `Chat memory set to ${Math.round(Number(v) / 1000)}k` : "Chat memory sized automatically"),
}
const DONE: Record<string, string> = {
  "gateway started": "Gateway restarted", update: "Sarissio update started", "engine update": "Engine update started",
  "control restart engine": "Engine restarted", "control stop engine": "Engine stopped", "control start engine": "Engine started",
  "rollback rehearsal": "Rollback rehearsal",
}

/** A recorded event in plain words, with how it went when that was not well. */
function told(what: string, outcome: string | null) {
  let text = DONE[what] ?? what.replace(/\bproxy\b/, "gateway").replace(/^./, (c) => c.toUpperCase())
  if (what.startsWith("settings ")) {
    try {
      const parts = Object.entries(JSON.parse(what.slice(9)) as Record<string, unknown>).map(([key, v]) => SETTING[key]?.(v) ?? `${key} set to ${v}`)
      text = parts.join(", ") || "Engine restarted with the same settings"
    } catch { /* an older record: shown as it was kept */ }
  }
  const fine = !outcome || ["done", "started", "old settings are back"].includes(outcome)
  return fine ? text : `${text}: ${outcome}`
}

/** Commands the model asked to run and what happened to the server, newest first. */
export function feed(status: Status, past: Past | null): Item[] {
  const now = Date.now() / 1000
  const all: Item[] = [
    ...(status.gateway?.watched ?? []).map((w) => ({ t: now - w.ago, text: w.command, title: `${w.command}${w.secrets ? " (reads secrets)" : ""}`, tone: w.flagged ? "var(--warn)" : "var(--ok)", flagged: w.flagged, score: w.score == null ? "—" : w.score.toFixed(2) })),
    ...(past?.events ?? []).map((e) => ({ t: e.t, text: told(e.what, e.outcome), title: told(e.what, e.outcome), tone: e.outcome?.startsWith("failed") ? "var(--err)" : "var(--line-strong)", flagged: false })),
  ].sort((a, b) => b.t - a.t)
  // Flagged commands stay in view however many harmless ones came after them.
  const kept = new Set([...all.filter((i) => i.flagged).slice(0, 5), ...all.filter((i) => !i.flagged)].slice(0, 8))
  return all.filter((i) => kept.has(i))
}
