import type { ReactNode } from "react"
import { Label } from "@/components/bits"
import { when, type Past } from "@/lib/past"
import type { Status } from "@/lib/studio"

function Block({ title, link, href, children }: { title: string; link: string; href: string; children: ReactNode }) {
  return (
    <div className="py-4">
      <div className="flex items-center justify-between mb-2">
        <Label>{title}</Label>
        <a href={href} className="text-[11.5px] hover:underline" style={{ color: "var(--accent)" }}>{link}</a>
      </div>
      {children}
    </div>
  )
}

type Item = { t: number; text: string; title: string; tone: string; flagged: boolean; score?: string }

const clock = (seconds: number) => new Date(seconds * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })

const gb = (bytes: number) => `${bytes} MiB`
const SETTING: Record<string, (v: unknown) => string> = {
  seqs: (v) => `Agents at once set to ${v}`,
  share: (v) => (v ? `GPU memory share set to ${v}%` : "GPU memory share set to automatic"),
  tp: (v) => `Cards for the model set to ${v}`,
  context: (v) => `Largest request set to ${Math.round(Number(v) / 1024)}k`,
  cache: (v) => `Cache precision set to ${v}`,
  guess: (v) => (v === 0 ? "Guess-ahead turned off" : `Guess-ahead set to ${v}`),
  threshold: (v) => `Cleanup set to ${Math.round(Number(v) * 100)}%`,
  headroom: (v) => `Memory left free set to ${gb(Number(v))}`,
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

/** What happened lately, and how quickly the model answered. */
export function Extras({ status, past }: { status: Status; past: Past | null }) {
  const { engine, gateway } = status
  const watched = gateway?.watched ?? []
  // Commands the model asked to run and what happened to the server, newest first.
  const now = Date.now() / 1000
  const all: Item[] = [
    ...watched.map((w) => ({ t: now - w.ago, text: w.command, title: `${w.command}${w.secrets ? " (reads secrets)" : ""}`, tone: w.flagged ? "var(--warn)" : "var(--ok)", flagged: w.flagged, score: w.score == null ? "—" : w.score.toFixed(2) })),
    ...(past?.events ?? []).map((e) => ({ t: e.t, text: told(e.what, e.outcome), title: told(e.what, e.outcome), tone: e.outcome?.startsWith("failed") ? "var(--err)" : "var(--line-strong, var(--ink-mut))", flagged: false })),
  ].sort((a, b) => b.t - a.t)
  // Flagged commands stay in view however many harmless ones came after them.
  const kept = new Set([...all.filter((i) => i.flagged).slice(0, 5), ...all.filter((i) => !i.flagged)].slice(0, 10))
  const feed = all.filter((i) => kept.has(i))
  const recent = past?.requests ?? []
  const firsts = recent.flatMap((r) => (r.first === null ? [] : [r.first])).sort((a, b) => a - b)
  const failed = recent.filter((r) => !r.ok).length
  const average = recent.length ? recent.reduce((sum, r) => sum + r.total, 0) / recent.length : null
  const line = (name: string, value: ReactNode) => (
    <div className="flex justify-between gap-3 py-0.5 mono text-[11.5px]">
      <span style={{ color: "var(--ink-mut)" }}>{name}</span>
      <span>{value}</span>
    </div>
  )

  return (
    <>
      <Block title="Activity" link="Logs" href="/logs">
        {feed.map((item, i) => (
          <div key={i} className="flex items-center gap-2 py-[3px] mono text-[11px] min-w-0" title={`${when(item.t)} · ${item.title}`}>
            <span className="w-[34px] shrink-0" style={{ color: "var(--ink-mut)" }}>{clock(item.t)}</span>
            <span className="dot shrink-0" style={{ width: 6, height: 6, background: item.tone }} />
            <span className={`truncate min-w-0 flex-1 ${item.score === undefined ? "font-sans text-[12px]" : ""} ${item.flagged ? "font-semibold" : ""}`} style={{ color: item.flagged ? "var(--warn)" : item.score === undefined ? "var(--ink-sec)" : undefined }}>{item.text}</span>
            {item.score !== undefined && <span className="shrink-0" style={{ color: "var(--ink-mut)" }}>{item.score}</span>}
          </div>
        ))}
        {!feed.length && <div className="text-[12px]" style={{ color: "var(--ink-mut)" }}>Nothing recorded yet.</div>}
        {!!watched.length && <div className="text-[11px] mt-1.5" style={{ color: "var(--ink-mut)" }}>{watched.filter((w) => w.flagged).length} flagged of the last {watched.length} calls</div>}
      </Block>

      <Block title="Cache & latency" link="History" href="/requests/finished">
        {line("Prefix cache hit", <span style={{ color: "var(--ok)" }}>{Number.isFinite(engine?.prefix_hit_rate) ? `${Math.round(100 * engine!.prefix_hit_rate)}%` : "—"}</span>)}
        {line("Median / max TTFT", firsts.length ? <>{firsts[Math.floor(firsts.length / 2)].toFixed(2)}s <span style={{ color: "var(--ink-mut)" }}>/ {firsts.at(-1)!.toFixed(2)}s</span></> : "—")}
        {line("Avg total time", average === null ? "—" : `${average.toFixed(1)}s`)}
        {line(`Last ${recent.length} requests`, <><span style={{ color: "var(--ok)" }}>{recent.length - failed} ok</span> · <span style={{ color: failed ? "var(--err)" : "var(--ink-mut)" }}>{failed} failed</span></>)}
      </Block>
    </>
  )
}
