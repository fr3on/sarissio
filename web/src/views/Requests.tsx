import { useState } from "react"
import { navigate } from "@/lib/router"
import { Empty, Seg, Table, num, td } from "@/components/bits"
import { Inspector, Pill } from "@/components/Inspector"
import { Totals } from "@/components/Totals"
import { k, secs } from "@/lib/format"
import { RANGES, reused, usePast, when } from "@/lib/past"
import type { Status } from "@/lib/studio"
import type { Ui } from "@/App"

const API: Record<string, string> = { "/v1/chat/completions": "chat", "/v1/messages": "messages", "/v1/responses": "responses", "/v1/completions": "completions", "/v1/embeddings": "embeddings" }
const or = (v: number | null, show: (n: number) => string = String) => (v === null ? "—" : show(v))

export function Requests({ status, ui, tab }: { status: Status; ui: Ui; tab: "live" | "finished" }) {
  const [filter, setFilter] = useState("all")
  const [query, setQuery] = useState("")
  const [range, setRange] = useState(0)
  const [picked, setPicked] = useState<number | null>(null)
  const past = usePast(tab === "finished" ? range : null)
  const active = status.gateway?.active ?? []
  const e = status.engine
  const writing = active.filter((r) => r.writing).length
  const q = query.trim().toLowerCase()

  const live = active.filter((r) => filter === "all" || (filter === "writing") === r.writing)
  const all = past?.requests ?? []
  const done = all.filter((r) => (filter === "all" || (filter === "ok") === r.ok) && `${when(r.t)} ${r.path}`.toLowerCase().includes(q))
  const chosen = picked === null ? null : (done[picked] ?? null)

  const used = e?.kv_tokens_used ?? 0
  const total = e?.kv_tokens_total || 1
  const asked = active.reduce((sum, r) => sum + r.context, 0)
  const scale = asked > used && asked ? used / asked : 1
  const go = (next: "live" | "finished") => (setFilter("all"), setPicked(null), navigate(next === "live" ? "/requests" : "/requests/finished"))

  return (
    <div className="flex flex-col h-full" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-6 md:px-8 pt-5 pb-4 b-b flex items-center justify-between gap-4 flex-wrap shrink-0">
        <div>
          <h1 className="text-[20px] font-semibold tracking-[-0.025em] m-0">Requests</h1>
          <div className="mono text-[11.5px] mt-1 flex items-center gap-2 flex-wrap" style={{ color: "var(--ink-mut)" }}>
            <span className="inline-flex items-center gap-1.5" style={{ color: active.length ? "var(--ok)" : "var(--ink-mut)" }}>
              <span className="dot" style={{ width: 6, height: 6, background: active.length ? "var(--ok)" : "var(--idle)" }} />{e?.running ?? 0} / {status.settings.seqs} slots
            </span>
            {e && <span>· {k(used)} / {k(total)} ctx{e.running ? ` · ${Math.round(e.decode_tps)} tok/s` : ""}</span>}
          </div>
        </div>
        <a href="/logs" className="btn btn-sm h-[30px]">View logs</a>
      </div>

      {tab === "live" && active.length > 0 && (
        <div className="px-6 md:px-8 py-3 b-b shrink-0 flex flex-col gap-2">
          <div className="h-[10px] w-full rounded-[4px] overflow-hidden flex gap-[1px]" style={{ background: "var(--bg-hover)" }} role="img" aria-label="Context pool in use">
            {active.map((r, i) => <div key={i} title={`about ${k(r.context)}`} style={{ width: `${(100 * r.context * scale) / total}%`, background: r.writing ? "var(--accent)" : "var(--warn)" }} />)}
          </div>
          <div className="flex items-center justify-between gap-3 flex-wrap mono text-[11px]" style={{ color: "var(--ink-mut)" }}>
            <span>{writing} writing · {active.length - writing} reading · {k(Math.max(0, total - used))} free</span>
            <span>{e && <span style={{ color: "var(--ok)" }}>{Math.round(100 * e.prefix_hit_rate)}% cache hit · </span>}{k(used)} / {k(total)}</span>
          </div>
        </div>
      )}

      <div className="px-6 md:px-8 py-2.5 b-b flex items-center justify-between gap-3 flex-wrap shrink-0" style={{ background: "var(--bg-subtle)" }}>
        <div className="flex items-center gap-2.5 flex-wrap">
          <Seg value={tab} onChange={go} options={[["live", `Live (${active.length})`], ["finished", "Finished"]]} />
          {tab === "live" ? (
            <>
              <Pill on={filter === "all"} label="All" count={active.length} onClick={() => setFilter("all")} />
              <Pill on={filter === "writing"} label="Writing" count={writing} dot="var(--accent)" onClick={() => setFilter("writing")} />
              <Pill on={filter === "reading"} label="Reading" count={active.length - writing} dot="var(--warn)" onClick={() => setFilter("reading")} />
            </>
          ) : (
            <>
              <Seg value={range} onChange={(r) => (setPicked(null), setRange(r))} options={RANGES} />
              <input type="text" value={query} onChange={(ev) => (setPicked(null), setQuery(ev.target.value))} placeholder="Search time or API..." className="h-[28px] w-[200px]" />
              <Pill on={filter === "all"} label="All" count={all.length} onClick={() => setFilter("all")} />
              <Pill on={filter === "ok"} label="OK" count={all.filter((r) => r.ok).length} dot="var(--ok)" onClick={() => setFilter("ok")} />
              <Pill on={filter === "error"} label="Error" count={all.filter((r) => !r.ok).length} dot="var(--err)" onClick={() => setFilter("error")} />
            </>
          )}
        </div>
        <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>
          {tab === "live" ? `${live.length} request(s)` : past && !past.error ? (past.total > all.length ? `latest ${all.length} of ${past.total}` : `${done.length} request(s)`) : ""}
        </span>
      </div>

      {tab === "finished" && done.length > 0 && <Totals requests={done} />}

      {tab === "live" ? (
        <div className="flex-1 overflow-auto">
          {ui.blocked ?? (!live.length ? <Empty title="Idle">Listening on <span className="mono">http://{status.address}/v1</span>.</Empty> : (
            <Table head={[["Slot"], ["Phase"], ["Messages", true], ["Context (est.)", true], ["Removed", true], ["Elapsed", true]]}>
              {live.map((r, i) => (
                <tr key={i} className="row-hover" onClick={() => ui.inspect(`Request ${i + 1}`, r)}>
                  <td className={`${td} mono text-[11.5px]`} style={{ color: "var(--ink-mut)" }}>{String(i + 1).padStart(2, "0")}</td>
                  <td className={td} style={{ color: r.writing ? "var(--accent)" : "var(--warn)" }}>{r.writing ? "writing" : "reading"}</td>
                  <td className={num}>{r.messages}</td>
                  <td className={num}>~{k(r.context)}</td>
                  <td className={num}>{r.removed ?? "—"}</td>
                  <td className={num}>{r.seconds}s</td>
                </tr>
              ))}
            </Table>
          ))}
        </div>
      ) : (
        <div className="flex-1 min-h-0 grid grid-cols-1 xl:grid-cols-12">
          <div className={`${chosen ? "xl:col-span-8" : "xl:col-span-12"} overflow-auto min-h-0`}>
            {!past ? <Empty title="Loading…">Reading the server's history.</Empty> : past.error ? <Empty title="No history" tone="var(--err)">{past.error}</Empty> : !done.length ? (
              <Empty title="Nothing here">No recorded request matches this range and filter.</Empty>
            ) : (
              <Table head={[["Time"], ["API"], ["Msgs", true], ["Tools", true], ["Context", true], ["Cached", true], ["Output", true], ["tok/s", true], ["TTFT", true], ["Total", true], ["Ended", true]]}>
                {done.map((r, i) => (
                  <tr key={i} className={`row-hover cursor-pointer ${picked === i ? "row-selected" : ""}`} onClick={() => setPicked(picked === i ? null : i)}>
                    <td className={`${td} mono text-[11.5px] whitespace-nowrap`}>{when(r.t)}</td>
                    <td className={`${td} mono text-[11.5px]`} style={{ color: "var(--ink-sec)" }}>{API[r.path] ?? r.path}</td>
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
            <Inspector place={`${picked! + 1}/${done.length}`} onClose={() => setPicked(null)} onStep={(by) => setPicked(Math.max(0, Math.min(done.length - 1, picked! + by)))}
              head={<span className="mono text-[11px] font-semibold px-2 py-0.5 rounded-full" style={chosen.ok ? { color: "var(--ok)", background: "var(--ok-soft)" } : { color: "var(--err)", background: "var(--err-soft)" }}>{chosen.ok ? "ok" : "error"}</span>}
              rows={[["Time", when(chosen.t)], ["API", chosen.path], ["Request id", chosen.id ?? "—"], ["Messages", or(chosen.messages)], ["Tools offered", or(chosen.tools)], ["Context", or(chosen.context, (n) => `${n.toLocaleString()} tokens`)], ["From cache", or(chosen.cached, (n) => `${n.toLocaleString()} · ${reused(chosen)}`)], ["Output", or(chosen.output, (n) => `${n.toLocaleString()} tokens`)], ["of which thinking", or(chosen.reasoning, (n) => `${n.toLocaleString()} tokens`)], ["Writing speed", or(chosen.speed, (n) => `${n.toFixed(1)} tok/s`)], ["First token", secs(chosen.first, 2)], ["Total", secs(chosen.total)], ["Ended", chosen.finish ?? (chosen.ok ? "ok" : "error")], ["Old thoughts removed", or(chosen.thoughts)], ["Repeats removed", or(chosen.repeats)]]}>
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

