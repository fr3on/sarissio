import { Activity, Inbox } from "lucide-react"
import { scheme } from "@/lib/scheme"
import { useState } from "react"
import { navigate } from "@/lib/router"
import { Empty, Seg, Table, num, td } from "@/components/bits"
import { Inspector, Pill } from "@/components/Inspector"
import { Totals } from "@/components/Totals"
import { k, secs, count } from "@/lib/format"
import { RANGES, reused, usePast, when } from "@/lib/past"
import type { Active, Status } from "@/lib/studio"
import type { Ui } from "@/App"

const API: Record<string, string> = { "/v1/chat/completions": "chat", "/v1/messages": "messages", "/v1/responses": "responses", "/v1/completions": "completions", "/v1/embeddings": "embeddings", "/v1/systemone": "decision" }
const or = (v: number | null, show: (n: number) => string = String) => (v === null ? "—" : show(v))

const shade = (r: Active) => (r.writing ? "var(--ink)" : "var(--idle)")

/** One mark for each request the server can answer at once; dark is writing, light is reading. */
function Slots({ seqs, active }: { seqs: number; active: Active[] }) {
  return (
    <div className="px-6 md:px-8 py-3 b-b shrink-0 flex gap-[3px]" role="img" aria-label={`${active.length} of ${seqs} slots in use`}>
      {Array.from({ length: Math.max(seqs, active.length) }, (_, i) => (
        <div key={i} className="h-[6px] flex-1 rounded-[2px]" style={{ background: active[i] ? shade(active[i]) : "var(--bg-hover)" }} />
      ))}
    </div>
  )
}

/** A request being answered: who asked, how much of the context it holds, and for how long. */
function Line({ n, r, limit, onClick }: { n: number; r: Active; limit: number; onClick: () => void }) {
  return (
    <button type="button" className="w-full text-left flex items-center gap-4 px-6 md:px-8 py-3 b-b row-hover cursor-pointer" onClick={onClick}>
      <span className="mono text-[11.5px] w-5 shrink-0" style={{ color: "var(--ink-mut)" }}>{n}</span>
      <span className="w-[190px] max-md:flex-1 min-w-0 shrink-0">
        <span className="block truncate text-[13px] font-semibold">{r.agent ?? "agent"}</span>
        <span className="block truncate mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{count(r.messages)} messages{r.removed ? ` · ${r.removed} removed` : ""}</span>
      </span>
      <span className="flex-1 h-[4px] rounded-full overflow-hidden max-md:hidden" style={{ background: "var(--bg-hover)" }} title={`about ${k(r.context)} of ${k(limit)}`}>
        <span className="block h-full" style={{ width: `${Math.min(100, (100 * r.context) / (limit || 1))}%`, background: shade(r) }} />
      </span>
      <span className="mono text-[11.5px] w-[44px] text-right shrink-0" style={{ color: "var(--ink-sec)" }}>{k(r.context)}</span>
      <span className="flex items-center gap-1.5 w-[70px] text-[11.5px] shrink-0" style={{ color: "var(--ink-sec)" }}>
        <span className="dot" style={{ width: 6, height: 6, background: shade(r) }} />{r.writing ? "Writing" : "Reading"}
      </span>
      <span className="mono text-[12.5px] font-semibold w-[44px] text-right shrink-0">{r.seconds}s</span>
    </button>
  )
}

export function Requests({ status, ui, tab }: { status: Status; ui: Ui; tab: "live" | "finished" }) {
  const [filter, setFilter] = useState("all")
  const [query, setQuery] = useState("")
  const [range, setRange] = useState(0)
  const [picked, setPicked] = useState<number | null>(null)
  const past = usePast(tab === "finished" ? range : null, 3000) // a finished request shows at once
  const active = status.gateway?.active ?? []
  const e = status.engine
  const writing = active.filter((r) => r.writing).length
  const q = query.trim().toLowerCase()

  const live = active.filter((r) => filter === "all" || (filter === "writing") === r.writing)
  const all = past?.requests ?? []
  const done = all.filter((r) => (filter === "all" || (filter === "ok") === r.ok) && `${when(r.t)} ${r.path} ${r.agent ?? ""} ${r.who ?? ""}`.toLowerCase().includes(q))
  const chosen = picked === null ? null : (done[picked] ?? null)

  const used = e?.kv_tokens_used ?? 0
  const total = e?.kv_tokens_total || 1
  const go = (next: "live" | "finished") => (setFilter("all"), setPicked(null), navigate(next === "live" ? "/requests" : "/requests/finished"))

  return (
    <div className="flex flex-col h-full" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-6 md:px-8 pt-5 pb-4 b-b flex items-center justify-between gap-4 flex-wrap shrink-0">
        <div>
          <h1 className="text-[20px] font-semibold tracking-[-0.025em] m-0">Requests</h1>
          <div className="mono text-[11.5px] mt-1 flex items-center gap-2 flex-wrap" style={{ color: "var(--ink-mut)" }}>
            <span className="inline-flex items-center gap-1.5" style={{ color: active.length ? "var(--ok)" : "var(--ink-mut)" }}>
              <span className="dot" style={{ width: 6, height: 6, background: active.length ? "var(--ok)" : "var(--idle)" }} />{status.external ? `${active.length} running` : `${e?.running ?? 0} / ${status.settings.seqs} agents`}
            </span>
            {e && !status.external && <span>· {k(used)} / {k(total)} ctx{e.running ? ` · ${Math.round(e.decode_tps)} tok/s` : ""} · {Math.round(100 * e.prefix_hit_rate)}% cache hit</span>}
          </div>
        </div>
        <a href="/logs" className="btn btn-sm h-[30px]">View logs</a>
      </div>

      {tab === "live" && <Slots seqs={status.settings.seqs} active={active} />}

      <div className="px-6 md:px-8 py-2.5 b-b flex items-center justify-between gap-3 flex-wrap shrink-0" style={{ background: "var(--bg-subtle)" }}>
        <div className="flex items-center gap-2.5 flex-wrap">
          <Seg value={tab} onChange={go} options={[["live", `Live (${active.length})`], ["finished", "Finished"]]} />
          {tab === "live" ? (
            <>
              <Pill on={filter === "all"} label="All" count={active.length} onClick={() => setFilter("all")} />
              <Pill on={filter === "writing"} label="Writing" count={writing} dot="var(--ink)" onClick={() => setFilter("writing")} />
              <Pill on={filter === "reading"} label="Reading" count={active.length - writing} dot="var(--idle)" onClick={() => setFilter("reading")} />
            </>
          ) : (
            <>
              <Seg value={range} onChange={(r) => (setPicked(null), setRange(r))} options={RANGES} />
              <input type="text" value={query} onChange={(ev) => (setPicked(null), setQuery(ev.target.value))} placeholder="Search time, API, agent..." className="h-[28px] w-[200px]" />
              <Pill on={filter === "all"} label="All" count={all.length} onClick={() => setFilter("all")} />
              <Pill on={filter === "ok"} label="OK" count={all.filter((r) => r.ok).length} dot="var(--ok)" onClick={() => setFilter("ok")} />
              <Pill on={filter === "error"} label="Error" count={all.filter((r) => !r.ok).length} dot="var(--err)" onClick={() => setFilter("error")} />
            </>
          )}
        </div>
        <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>
          {tab === "live" ? `${live.length} request(s)` : past && !past.error ? (past.total > all.length ? `latest ${count(all.length)} of ${count(past.total)}` : `${count(done.length)} request(s)`) : ""}
        </span>
      </div>

      {tab === "finished" && done.length > 0 && <Totals requests={done} />}

      {tab === "live" ? (
        <div className="flex-1 overflow-auto">
          {ui.blocked ?? (!live.length ? <Empty title="Idle" icon={<Activity size={20} />}>Listening on <span className="mono">{scheme(status)}://{status.address}/v1</span>.</Empty> : (
            <div>
              {live.map((r, i) => <Line key={i} n={active.indexOf(r) + 1} r={r} limit={status.settings.context} onClick={() => ui.inspect(`Request ${active.indexOf(r) + 1}`, r)} />)}
            </div>
          ))}
        </div>
      ) : (
        <div className="flex-1 min-h-0 grid grid-cols-1 xl:grid-cols-12">
          <div className={`${chosen ? "xl:col-span-8" : "xl:col-span-12"} overflow-auto min-h-0`}>
            {!past ? <Empty title="Loading…">Reading the server's history.</Empty> : past.error ? <Empty title="No history" tone="var(--err)">{past.error}</Empty> : !done.length ? (
              <Empty title="Nothing here" icon={<Inbox size={20} />}>No recorded request matches this range and filter.</Empty>
            ) : (
              <Table head={[["Time"], ["API"], ["Agent"], ["Msgs", true], ["Tools", true], ["Context", true], ["Cached", true], ["Output", true], ["tok/s", true], ["TTFT", true], ["Total", true], ["Ended", true]]}>
                {done.map((r, i) => (
                  <tr key={i} className={`row-hover cursor-pointer ${picked === i ? "row-selected" : ""}`} onClick={() => setPicked(picked === i ? null : i)}>
                    <td className={`${td} mono text-[11.5px] whitespace-nowrap`}>{when(r.t)}</td>
                    <td className={`${td} mono text-[11.5px]`} style={{ color: "var(--ink-sec)" }}>{API[r.path] ?? r.path}</td>
                    <td className={`${td} text-[11.5px] whitespace-nowrap`}>{r.agent ?? "—"}{r.who ? <span style={{ color: "var(--ink-mut)" }}> · {r.who}</span> : null}</td>
                    <td className={num}>{or(r.messages)}</td>
                    <td className={num}>{or(r.tools)}</td>
                    <td className={num}>{or(r.context, k)}</td>
                    <td className={num} style={{ color: "var(--ok)" }}>{reused(r)}</td>
                    <td className={num}>{or(r.output, k)}</td>
                    <td className={num}>{or(r.speed, (n) => n.toFixed(1))}</td>
                    <td className={num}>{secs(r.first, 2)}</td>
                    <td className={num}>{secs(r.total)}</td>
                    <td className={`${td} text-right text-[11.5px] font-medium whitespace-nowrap`} style={{ color: r.ok ? "var(--ok)" : "var(--err)" }}>{r.finish ?? (r.ok ? "ok" : "error")}</td>
                  </tr>
                ))}
              </Table>
            )}
          </div>
          {chosen && (
            <Inspector place={`${count(picked! + 1)}/${count(done.length)}`} onClose={() => setPicked(null)} onStep={(by) => setPicked(Math.max(0, Math.min(done.length - 1, picked! + by)))}
              head={<span className="mono text-[11px] font-semibold px-2 py-0.5 rounded-full" style={chosen.ok ? { color: "var(--ok)", background: "var(--ok-soft)" } : { color: "var(--err)", background: "var(--err-soft)" }}>{chosen.ok ? "ok" : "error"}</span>}
              rows={[["Time", when(chosen.t)], ["API", chosen.path], ["Agent", chosen.agent ?? "—"], ["Key", chosen.who ?? "—"], ["Request id", chosen.id ?? "—"], ["Messages", or(chosen.messages)], ["Tools offered", or(chosen.tools)], ["Context", or(chosen.context, (n) => `${n.toLocaleString()} tokens`)], ["From cache", or(chosen.cached, (n) => `${n.toLocaleString()} · ${reused(chosen)}`)], ["Output", or(chosen.output, (n) => `${n.toLocaleString()} tokens`)], ["of which thinking", or(chosen.reasoning, (n) => `${n.toLocaleString()} tokens`)], ["Writing speed", or(chosen.speed, (n) => `${n.toFixed(1)} tok/s`)], ["First token", secs(chosen.first, 2)], ["Total", secs(chosen.total)], ["Ended", chosen.finish ?? (chosen.ok ? "ok" : "error")], ["Old thoughts removed", or(chosen.thoughts)], ["Repeats removed", or(chosen.repeats)]]}>
              <div className="flex gap-2 flex-wrap">
                <button className="btn btn-sm" onClick={() => ui.copy(JSON.stringify(chosen), "Copied request")}>Copy</button>
                <a href="/logs" className="btn btn-sm">View logs</a>
              </div>
            </Inspector>
          )}
        </div>
      )}
    </div>
  )
}

