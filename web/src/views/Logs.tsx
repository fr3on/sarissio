import { useEffect, useMemo, useRef, useState } from "react"
import { count as grouped } from "@/lib/format"
import { Seg, num, td } from "@/components/bits"
import { Inspector, Pill } from "@/components/Inspector"
import { cacheShare, flags, group, keyed, parseLine, running, windowStart, type Item, type Level, type Line, type Request, type Source } from "@/lib/logs"
import { navigate, to } from "@/lib/router"
import { usePast, type Recorded } from "@/lib/past"
import { remote } from "@/lib/studio"
import type { Ui } from "@/App"

export type LogView = "requests" | "raw" | Source

const COLOR: Record<Source, string> = { engine: "var(--accent)", gateway: "var(--ok)", events: "var(--warn)" }
const LEVEL: Record<Level, string> = { INFO: "var(--ink-mut)", WARN: "var(--warn)", ERR: "var(--err)" }
const SLICES = 60

/** Times are shown as the server's journal prints them, "Dec 22 15:59:09"; events get the same shape. */
const stamp = (ms: number) => {
  const d = new Date(ms)
  return `${d.toLocaleString("en", { month: "short" })} ${String(d.getDate()).padStart(2, "0")} ${d.toLocaleTimeString("en-GB")}`
}
const n = (v: number | null) => (v === null ? "—" : v >= 10_000 ? `${(v / 1000).toFixed(1)}k` : v.toLocaleString("en"))
const unit = (v: number | null, after: string) => (v === null ? "—" : `${v}${after}`)

function Chip({ tone, children }: { tone: "bad" | "meh" | "run" | "plain"; children: string }) {
  const look = { bad: ["var(--err)", "var(--err-soft)"], meh: ["var(--warn)", "var(--warn-soft)"], run: ["var(--accent)", "var(--accent-soft)"], plain: ["var(--ink-sec)", "var(--bg-hover)"] }[tone]
  return <span className="ml-1 text-[10px] font-semibold font-sans px-1.5 py-0.5 rounded whitespace-nowrap" style={{ color: look[0], background: look[1] }}>{children}</span>
}

function Ended({ item }: { item: Item }) {
  const r = item.req!
  if (!r.done) return running(item) ? <Chip tone="run">running</Chip> : <Chip tone="plain">no end seen</Chip>
  const found = flags(r)
  return (
    <>
      <Chip tone={item.lvl === "ERR" || found.some((f) => f.bad) ? "bad" : "plain"}>{r.finish ?? "done"}</Chip>
      {found.map((f) => <Chip key={f.text} tone={f.bad ? "bad" : "meh"}>{f.text}</Chip>)}
    </>
  )
}

/** Two parts of one amount, as a single bar. */
function Split({ whole, parts }: { whole: number; parts: [number, string][] }) {
  return (
    <div className="flex h-[9px] rounded-[5px] overflow-hidden mt-1 mb-0.5" style={{ background: "var(--bg-hover)" }}>
      {parts.map(([size, color], i) => <i key={i} style={{ width: `${(100 * size) / (whole || 1)}%`, background: color }} />)}
    </div>
  )
}

function Bars({ r }: { r: Request }) {
  const share = cacheShare(r)
  const note = "text-[11px]"
  const muted = { color: "var(--ink-mut)" }
  const none = r.finish === "length" && flags(r).some((f) => f.bad) && (r.reasoning ?? 0) >= (r.output ?? 0)
  return (
    <>
      {none && (
        <div className="rounded-[8px] px-2.5 py-2 text-[12px]" style={{ color: "var(--err)", background: "var(--err-soft)" }}>
          All {n(r.output)} tokens were thinking. It reached the limit and gave no answer{r.took === null ? "" : ` (${r.took}s)`}.
        </div>
      )}
      {share !== null && (
        <div>
          <div className="text-[12px]">Prompt {n(r.prompt)} tok</div>
          <Split whole={r.prompt!} parts={[[r.cached!, "var(--ok)"], [r.prompt! - r.cached!, "var(--line-strong)"]]} />
          <div className={note} style={muted}>{share}% from cache · {n(r.prompt! - r.cached!)} read again</div>
        </div>
      )}
      {r.output !== null && r.reasoning !== null && (
        <div>
          <div className="text-[12px]">Output {n(r.output)}{r.max === null ? "" : ` of ${n(r.max)} max`}</div>
          <Split whole={r.max ?? r.output} parts={[[r.reasoning, "var(--warn)"], [r.output - r.reasoning, "var(--accent)"]]} />
          <div className={note} style={muted}>{n(r.reasoning)} thinking · {n(r.output - r.reasoning)} answer</div>
        </div>
      )}
    </>
  )
}

function details(item: Item, seen: Recorded | undefined): [string, string][] {
  const r = item.req
  if (!r) return [["Time", item.lines[0].ts], ["Source", item.lines[0].src]]
  const rows: [string, string][] = [["Time", item.lines[0].ts], ["Model", r.model ?? "—"], ["Messages", n(r.messages)], ["Tools offered", n(r.tools)]]
  if (!r.done) return [...rows, ["Prompt", unit(r.prompt, " tok")]]
  rows.push(["First token", unit(r.ttft, "s")], ["Speed", unit(r.speed, " tok/s")], ["Duration", unit(r.took, "s")])
  // The gateway's counts are filed under the engine's id by time, within two seconds.
  if (seen && seen.thoughts !== null) rows.push(["Old thoughts removed", n(seen.thoughts)], ["Repeats removed", n(seen.repeats)])
  return rows
}

export function Logs({ ui, view }: { ui: Ui; view: LogView }) {
  const [journal, setJournal] = useState<Omit<Line, "key">[]>([])
  const [lvl, setLvl] = useState<"all" | "problems" | "WARN" | "ERR">("all")
  const [slice, setSlice] = useState<{ from: number; to: number } | null>(null) // the part of the timeline picked
  const [query, setQuery] = useState("")
  const [follow, setFollow] = useState(true)
  const [paused, setPaused] = useState(false)
  const [wrap, setWrap] = useState(false)
  const [hidden, setHidden] = useState<Set<string>>(new Set())
  const [picked, setPicked] = useState<string | null>(null)
  const [note, setNote] = useState("Loading…")
  const box = useRef<HTMLDivElement>(null)
  const past = usePast(paused ? null : 0, 3000) // events and recorded requests, as they happen
  const [kept, setKept] = useState(past) // what was last read stays on screen while paused

  useEffect(() => {
    if (past && !past.error) setKept(past)
  }, [past])

  useEffect(() => {
    if (paused) return
    let timer: number
    let stopped = false
    const load = async () => {
      const [a, b] = await Promise.all((["engine", "gateway"] as const).map((service) => remote<{ lines: string[] }>("logs", { service })))
      if (stopped) return
      setNote(a.error ?? b.error ?? "")
      if (!a.error && !b.error) setJournal([...a.lines.map((t) => parseLine("engine", t)), ...b.lines.map((t) => parseLine("gateway", t))])
      timer = window.setTimeout(load, 3000)
    }
    load()
    return () => {
      stopped = true
      clearTimeout(timer)
    }
  }, [paused])

  const events = useMemo(() => (kept?.events ?? []).map((e): Omit<Line, "key"> => ({
    at: e.t * 1000,
    ts: stamp(e.t * 1000),
    src: "events",
    lvl: e.outcome && e.outcome !== "done" ? "ERR" : "INFO",
    msg: (e.outcome ? `${e.what} · ${e.outcome}` : e.what).replace(/\bproxy\b/, "gateway"),
  })), [kept])

  const items = useMemo(() => {
    // Events are kept for ever and journals are not: older ones would only stretch the timeline.
    const services = (["engine", "gateway"] as const).map((src) => journal.filter((l) => l.src === src))
    // The raw view shows every line that was sent; requests start where both services have spoken.
    const since = view === "events" ? 0 : windowStart(services, view === "requests" ? 1000 : Infinity)
    const lines = keyed([...journal, ...events]).filter((l) => l.at >= since).sort((x, y) => x.at - y.at)
    const source = view === "requests" || view === "raw" ? null : view
    const mine = lines.filter((l) => !hidden.has(l.key) && (!source || l.src === source))
    return view === "requests" ? group(mine) : mine.map((l): Item => ({ key: l.key, at: l.at, lvl: l.lvl, lines: [l], req: null }))
  }, [journal, events, hidden, view])

  const raw = view !== "requests"
  // In the raw view each line is its own row, but a request's flags still belong to its lines.
  const requests = useMemo(() => {
    const byId = new Map<string, Item>()
    for (const item of group(keyed(journal).sort((x, y) => x.at - y.at))) if (item.req) byId.set(item.req.id, item)
    return byId
  }, [journal])
  const whole = (item: Item) => (raw ? requests.get(item.lines[0].msg.match(/^req (\S+) /)?.[1] ?? "") : item.req ? item : undefined)
  const flagged = (item: Item) => flags(whole(item)?.req ?? null).length > 0

  const first = items[0]?.at ?? 0
  const latest = items.reduce((t, i) => Math.max(t, i.at), 0)
  const width = Math.max(1, Math.ceil((latest - first + 1) / (SLICES - 1) / 1000)) * 1000
  const inSlice = (item: Item) => slice === null || (item.at >= slice.from && item.at < slice.to)
  const slices = Array.from({ length: items.length ? SLICES : 0 }, (_, i) => ({ at: Math.floor(first / width) * width + i * width, ok: 0, odd: 0, errors: 0 }))
  for (const item of items) {
    const part = slices[Math.min(SLICES - 1, Math.floor(item.at / width) - Math.floor(first / width))]
    if (item.lvl === "ERR") part.errors++
    else if (whole(item)) part[flagged(item) ? "odd" : "ok"]++
  }
  const tallest = Math.max(1, ...slices.map((s) => s.ok + s.odd + s.errors))

  // The bars move as lines come and go; the picked stretch of time does not.
  const on = (from: number) => slice !== null && from < slice.to && from + width > slice.from
  const q = query.trim().toLowerCase()
  const shown = items.filter((i) => inSlice(i)
    && (lvl === "all" || (lvl === "problems" ? flagged(i) : i.lvl === lvl))
    && (!q || i.lines.some((l) => `${l.ts} ${l.msg}`.toLowerCase().includes(q))))
    .reverse() // newest on top
  const count = (test: (i: Item) => boolean) => items.filter((i) => inSlice(i) && test(i)).length
  const warnings = count((i) => i.lvl === "WARN")
  const at = shown.findIndex((i) => i.key === picked)
  const chosen = at < 0 ? null : shown[at]
  const about = chosen ? (whole(chosen) ?? chosen) : null
  const text = () => [...shown].reverse().flatMap((i) => i.lines).map((l) => `${l.ts} [${l.src}] ${l.lvl} ${l.msg}`).join("\n")

  useEffect(() => {
    if (follow && !chosen && slice === null && box.current) box.current.scrollTop = 0
  }, [shown.length, latest, follow, view])

  const save = () => {
    const link = document.createElement("a")
    link.href = URL.createObjectURL(new Blob([text()], { type: "text/plain" }))
    link.download = "sarissio-logs.txt"
    link.click()
    URL.revokeObjectURL(link.href)
  }
  const show = (next: LogView) => (setPicked(null), navigate(to("logs", next === "requests" ? "" : next)))
  const button = "btn btn-sm h-[30px]"
  const pick = (item: Item) => () => setPicked(picked === item.key ? null : item.key)
  const rowClass = (item: Item) => `row-hover cursor-pointer align-top ${picked === item.key ? "row-selected" : ""}`
  const rowStyle = (item: Item) => ({ boxShadow: item.lvl === "INFO" ? undefined : `inset 2px 0 0 ${LEVEL[item.lvl]}`, background: item.lvl === "ERR" ? "var(--err-soft)" : undefined })
  const time = "py-1.5 pl-6 md:pl-8 pr-3 whitespace-nowrap text-[11px]"
  const head = (name: string, right = false) => <th key={name} className={`py-2 px-3 first:pl-6 md:first:pl-8 font-medium ${right ? "text-right" : ""}`}>{name}</th>

  return (
    <div className="flex flex-col h-full" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-6 md:px-8 pt-5 pb-4 b-b flex items-center justify-between gap-4 flex-wrap shrink-0">
        <div className="flex items-center gap-3 flex-wrap">
          <h1 className="text-[20px] font-semibold tracking-[-0.025em] m-0">Logs</h1>
          <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] font-medium" style={paused ? { color: "var(--warn)", background: "var(--warn-soft)" } : { color: "var(--ok)", background: "var(--ok-soft)" }}>
            <span className={`dot ${paused ? "" : "pulse"}`} style={{ width: 6, height: 6, background: paused ? "var(--warn)" : "var(--ok)" }} />{paused ? "Paused" : "Live tail"}
          </span>
          <Seg value={raw ? "raw" : "requests"} onChange={show} options={[["requests", "Requests"], ["raw", "Raw lines"]]} />
          {raw && <Seg value={view} onChange={show} options={[["raw", "all"], ["engine", "engine"], ["gateway", "gateway"], ["events", "events"]]} />}
        </div>
        <div className="flex items-center gap-1.5 flex-wrap">
          <button className={`${button} ${follow ? "btn-primary" : ""}`} aria-pressed={follow} onClick={() => setFollow(!follow)}>Auto-scroll</button>
          <button className={button} onClick={() => setPaused(!paused)}>{paused ? "Resume" : "Pause"}</button>
          <button className={button} onClick={save}>Export</button>
          <button className={button} onClick={() => ui.copy(text(), `Copied ${shown.flatMap((i) => i.lines).length} line(s)`)}>Copy</button>
          <button className={button} title="Clears this view only; the server keeps its logs" onClick={() => (setPicked(null), setSlice(null), setHidden(new Set([...hidden, ...items.flatMap((i) => i.lines.map((l) => l.key))])))}>Clear</button>
        </div>
      </div>

      <div className="px-6 md:px-8 py-2.5 b-b flex items-center justify-between gap-3 flex-wrap shrink-0" style={{ background: "var(--bg-subtle)" }}>
        <div className="flex items-center gap-2 flex-wrap flex-1 min-w-0">
          <input type="text" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search request id or text..." className="h-[28px] flex-1 min-w-[220px] max-w-[440px]" />
          <Pill on={lvl === "all"} label="All" count={count(() => true)} onClick={() => setLvl("all")} />
          <Pill on={lvl === "problems"} label="Problems" count={count(flagged)} dot="var(--warn)" onClick={() => setLvl("problems")} />
          {(warnings > 0 || lvl === "WARN") && <Pill on={lvl === "WARN"} label="Warnings" count={warnings} dot="var(--warn)" onClick={() => setLvl("WARN")} />}
          <Pill on={lvl === "ERR"} label="Errors" count={count((i) => i.lvl === "ERR")} dot="var(--err)" onClick={() => setLvl("ERR")} />
          {slice !== null && <button className="btn btn-sm" onClick={() => setSlice(null)}>From {stamp(slice.from).slice(7)} · clear</button>}
        </div>
        <div className="flex items-center gap-3">
          {raw && <button className="text-[11.5px] bg-transparent border-0 p-0 cursor-pointer hover:underline" style={{ color: "var(--ink-mut)" }} onClick={() => setWrap(!wrap)}>Wrap: {wrap ? "On" : "Off"}</button>}
          <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{grouped(shown.length)} {raw ? "lines" : "rows"}</span>
        </div>
      </div>

      {slices.length > 0 && (
        <div className="px-6 md:px-8 pt-2 pb-1.5 b-b shrink-0">
          <div className="flex items-end gap-[3px] h-[34px]">
            {slices.map((s) => {
              const label = `${stamp(s.at)}: ${s.ok + s.odd} ${raw ? "request lines" : "requests"}${s.odd ? `, ${s.odd} with a problem` : ""}${s.errors ? `, ${s.errors} error(s)` : ""}`
              return (
                <button key={s.at} type="button" title={label} aria-label={label} aria-pressed={on(s.at)} onClick={() => (setPicked(null), setSlice(on(s.at) ? null : { from: s.at, to: s.at + width }))}
                  className="flex-1 h-full flex flex-col justify-end border-0 p-0 rounded-[2px] cursor-pointer" style={{ background: on(s.at) ? "var(--bg-hover)" : "transparent" }}>
                  {([[s.errors, "var(--err)"], [s.odd, "var(--warn)"], [s.ok, "var(--line-strong)"]] as const).map(([size, color]) => size > 0 && <i key={color} className="block w-full rounded-[1px]" style={{ height: `${Math.max(8, (100 * size) / tallest)}%`, background: color }} />)}
                </button>
              )
            })}
          </div>
          <div className="flex justify-between gap-3 mono text-[10px] mt-1" style={{ color: "var(--ink-mut)" }}>
            <span>{stamp(first)}</span>
            <span className="hidden md:inline font-sans">grey fine · amber problem · red error · click to filter</span>
            <span>{stamp(latest)}</span>
          </div>
        </div>
      )}

      <div className="flex-1 min-h-0 grid grid-cols-1 xl:grid-cols-12">
        <div ref={box} className={`${chosen ? "xl:col-span-8" : "xl:col-span-12"} overflow-auto min-h-0`}>
          {note && <div className="px-8 py-3 text-[12px]" style={{ color: "var(--ink-mut)" }}>{note}</div>}
          <table className="w-full text-left border-collapse mono text-[11.5px]">
            <thead className="sticky top-0 z-10" style={{ background: "var(--bg-canvas)" }}>
              <tr className="b-b text-[10.5px] font-sans" style={{ color: "var(--ink-mut)" }}>
                {raw ? ["Time", "Source", "Level", "Event"].map((name) => head(name)) : [head("Time"), head("Request"), ...["Prompt", "Cache", "Output", "Thinking", "tok/s", "TTFT", "Took"].map((name) => head(name, true)), head("Ended")]}
              </tr>
            </thead>
            <tbody className="divide-y">
              {shown.map((item) => {
                const l = item.lines[0]
                const r = item.req
                if (raw) return (
                  <tr key={item.key} className={rowClass(item)} style={rowStyle(item)} onClick={pick(item)}>
                    <td className={time} style={{ color: "var(--ink-mut)" }}>{l.ts}</td>
                    <td className="py-1.5 px-3 text-[11px]" style={{ color: COLOR[l.src] }}>{l.src}</td>
                    <td className="py-1.5 px-3 text-[10.5px] font-semibold" style={{ color: LEVEL[l.lvl] }}>{l.lvl}</td>
                    <td className={`py-1.5 px-3 leading-[1.55] ${wrap ? "break-all" : "truncate max-w-[1px] w-full"}`}>{l.msg}</td>
                  </tr>
                )
                if (!r) return (
                  <tr key={item.key} className={rowClass(item)} style={rowStyle(item)} onClick={pick(item)}>
                    <td className={time} style={{ color: "var(--ink-mut)" }}>{l.ts}</td>
                    <td colSpan={9} className="py-1.5 px-3 text-[11px] max-w-[1px] truncate" style={{ color: item.lvl === "INFO" ? "var(--ink-mut)" : LEVEL[item.lvl] }}>
                      <span style={{ color: COLOR[l.src] }}>{l.src}</span> · {l.msg}
                    </td>
                  </tr>
                )
                const share = cacheShare(r)
                return (
                  <tr key={item.key} className={rowClass(item)} style={rowStyle(item)} onClick={pick(item)}>
                    <td className={time} style={{ color: "var(--ink-mut)" }}>{l.ts}</td>
                    <td className={`${td} whitespace-nowrap`}>{r.short}{r.messages !== null && <span className="ml-2" style={{ color: "var(--ink-mut)" }}>{grouped(r.messages)} msgs</span>}</td>
                    <td className={num}>{n(r.prompt)}</td>
                    <td className={`${num} whitespace-nowrap`}>
                      {share === null ? "—" : <><span className="inline-block w-[42px] h-[5px] mr-1.5 rounded-full overflow-hidden align-middle" style={{ background: "var(--bg-hover)" }}><span className="block h-full" style={{ width: `${share}%`, background: "var(--ok)" }} /></span>{share}%</>}
                    </td>
                    <td className={num}>{n(r.output)}</td>
                    <td className={num}>{n(r.reasoning)}</td>
                    <td className={num}>{r.speed ?? "—"}</td>
                    <td className={num}>{unit(r.ttft, "s")}</td>
                    <td className={num}>{unit(r.took, "s")}</td>
                    <td className={`${td} whitespace-nowrap`}><Ended item={item} /></td>
                  </tr>
                )
              })}
            </tbody>
          </table>
          {!shown.length && !note && <div className="py-16 text-center text-[12.5px]" style={{ color: "var(--ink-mut)" }}>No log lines match.</div>}
        </div>
        {chosen && about && (
          <Inspector place={`${grouped(at + 1)}/${grouped(shown.length)}`} onClose={() => setPicked(null)} onStep={(by) => setPicked(shown[Math.max(0, Math.min(shown.length - 1, at + by))].key)}
            head={about.req
              ? <span className="mono text-[11.5px] font-semibold">{about.req.short}<Ended item={about} /></span>
              : <span className="mono text-[11px] font-semibold" style={{ color: LEVEL[about.lvl] }}>{about.lvl}</span>}
            lead={about.req && <Bars r={about.req} />}
            rows={details(about, about.req ? kept?.requests.find((x) => x.id === about.req!.id) : undefined)}>
            {about.req && !about.lines.some((l) => !l.msg.includes(" done ")) && <div className="text-[11px]" style={{ color: "var(--ink-mut)" }}>Its start line is older than the lines loaded.</div>}
            <pre className="m-0 p-3 rounded-[6px] b-all mono text-[11px] leading-[1.6] whitespace-pre-wrap break-all" style={{ background: "var(--bg-canvas)" }}>{about.lines.map((l) => l.msg).join("\n\n")}</pre>
            <div className="flex gap-2 flex-wrap">
              <button className="btn btn-sm" onClick={() => ui.copy(about.lines.map((l) => l.msg).join("\n"), "Copied")}>Copy</button>
              {about.req && <a href="/requests/finished" className="btn btn-sm">Open Requests</a>}
            </div>
          </Inspector>
        )}
      </div>
    </div>
  )
}
