import { useEffect, useMemo, useRef, useState } from "react"
import { Seg } from "@/components/bits"
import { Inspector, Pill } from "@/components/Inspector"
import { navigate, to } from "@/lib/router"
import { usePast } from "@/lib/past"
import { remote } from "@/lib/studio"
import type { Ui } from "@/App"

type Source = "engine" | "proxy" | "events"
type Line = { ts: string; src: Source; lvl: "INFO" | "WARN" | "ERR"; msg: string }
export type LogSource = "all" | Source

const key = (l: Line) => `${l.ts} ${l.src} ${l.msg}`
const COLOR: Record<Source, string> = { engine: "var(--accent)", proxy: "var(--ok)", events: "var(--warn)" }
/** The service is still called agent-proxy; people see "gateway". */
const named = (src: Source) => (src === "proxy" ? "gateway" : src)
const LEVEL = { INFO: "var(--ink-mut)", WARN: "var(--warn)", ERR: "var(--err)" }

function parse(src: "engine" | "proxy", text: string): Line {
  const m = text.match(/^(\w{3} +\d+ [\d:]+) \S+ [^:]+: (.*)$/)
  const raw = m?.[2] ?? text
  const msg = raw.replace(/^[IWE] /, "")
  const lvl = raw.startsWith("E ") || /failed|error|panic/i.test(msg) ? "ERR" : raw.startsWith("W ") || /warn/i.test(msg) ? "WARN" : "INFO"
  return { ts: m?.[1] ?? "", src, lvl, msg }
}

/** Short facts found in a line, shown at its end. */
function tags(msg: string) {
  const found: string[] = []
  const id = msg.match(/^req \S+?-?([0-9a-f]{6})[0-9a-f]* /)
  if (id) found.push(id[1])
  const speed = msg.match(/([\d.]+) tok\/s/)
  if (speed) found.push(`${speed[1]} tok/s`)
  const first = msg.match(/ttft=([\d.]+s)/)
  if (first) found.push(`ttft ${first[1]}`)
  return found
}

/** The server's journal prints "Dec 22 15:59:09"; events get the same shape. */
const stamp = (seconds: number) => {
  const d = new Date(seconds * 1000)
  return `${d.toLocaleString("en", { month: "short" })} ${String(d.getDate()).padStart(2, "0")} ${d.toLocaleTimeString("en-GB")}`
}

/** "Dec 22 15:59:09" as a number, for ordering across months. */
const moment = (ts: string) => Date.parse(`${ts.replace(/ (\d\d:)/, ` ${new Date().getFullYear()} $1`)}`) || 0

export function Logs({ ui, src }: { ui: Ui; src: LogSource }) {
  const [journal, setJournal] = useState<Line[]>([])
  const [events, setEvents] = useState<Line[]>([])
  const [lvl, setLvl] = useState("all")
  const [query, setQuery] = useState("")
  const [follow, setFollow] = useState(true)
  const [paused, setPaused] = useState(false)
  const [wrap, setWrap] = useState(false)
  const [hidden, setHidden] = useState<Set<string>>(new Set())
  const [picked, setPicked] = useState<string | null>(null)
  const [note, setNote] = useState("Loading…")
  const box = useRef<HTMLDivElement>(null)
  const past = usePast(paused ? null : 0) // events, every half minute

  useEffect(() => {
    if (paused) return
    let timer: number
    let stopped = false
    const load = async () => {
      const [a, b] = await Promise.all((["engine", "proxy"] as const).map((service) => remote<{ lines: string[] }>("logs", { service })))
      if (stopped) return
      setNote(a.error ?? b.error ?? "")
      if (!a.error && !b.error) setJournal([...a.lines.map((t) => parse("engine", t)), ...b.lines.map((t) => parse("proxy", t))])
      timer = window.setTimeout(load, 3000)
    }
    load()
    return () => {
      stopped = true
      clearTimeout(timer)
    }
  }, [paused])

  useEffect(() => {
    if (!past || past.error) return
    setEvents((past.events ?? []).map((e) => ({
      ts: stamp(e.t),
      src: "events",
      lvl: e.outcome && e.outcome !== "done" ? "ERR" : "INFO",
      msg: (e.outcome ? `${e.what} · ${e.outcome}` : e.what).replace(/\bproxy\b/, "gateway"),
    })))
  }, [past])
  const lines = useMemo(() => [...journal, ...events].sort((x, y) => moment(x.ts) - moment(y.ts)), [journal, events])

  const mine = lines.filter((l) => (src === "all" || l.src === src) && !hidden.has(key(l)))
  const shown = mine.filter((l) => (lvl === "all" || l.lvl === lvl) && `${l.ts} ${l.msg}`.toLowerCase().includes(query.toLowerCase()))
  const count = (level: Line["lvl"]) => mine.filter((l) => l.lvl === level).length
  const at = shown.findIndex((l) => key(l) === picked)
  const chosen = at < 0 ? null : shown[at]
  const text = () => shown.map((l) => `${l.ts} [${named(l.src)}] ${l.lvl} ${l.msg}`).join("\n")

  // One bar per slice of the lines on screen, coloured by the worst level in it.
  const size = Math.max(1, Math.ceil(shown.length / 60))
  const bars = Array.from({ length: Math.ceil(shown.length / size) }, (_, i) => shown.slice(i * size, (i + 1) * size))

  useEffect(() => {
    if (follow && !chosen && box.current) box.current.scrollTop = box.current.scrollHeight
  }, [shown.length, lines, follow])

  const save = () => {
    const link = document.createElement("a")
    link.href = URL.createObjectURL(new Blob([text()], { type: "text/plain" }))
    link.download = "sarissio-logs.txt"
    link.click()
    URL.revokeObjectURL(link.href)
  }
  const button = "btn btn-sm h-[30px]"

  return (
    <div className="flex flex-col h-full" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-6 md:px-8 pt-5 pb-4 b-b flex items-center justify-between gap-4 flex-wrap shrink-0">
        <div className="flex items-center gap-3 flex-wrap">
          <h1 className="text-[20px] font-semibold tracking-[-0.025em] m-0">Logs</h1>
          <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] font-medium" style={paused ? { color: "var(--warn)", background: "var(--warn-soft)" } : { color: "var(--ok)", background: "var(--ok-soft)" }}>
            <span className={`dot ${paused ? "" : "pulse"}`} style={{ width: 6, height: 6, background: paused ? "var(--warn)" : "var(--ok)" }} />{paused ? "Paused" : "Live tail"}
          </span>
          <Seg value={src} onChange={(s) => navigate(to("logs", s === "all" ? "" : s))} options={[["all", "all"], ["engine", "engine"], ["proxy", "gateway"], ["events", "events"]]} />
        </div>
        <div className="flex items-center gap-1.5 flex-wrap">
          <button className={`${button} ${follow ? "btn-primary" : ""}`} aria-pressed={follow} onClick={() => setFollow(!follow)}>Auto-scroll</button>
          <button className={button} onClick={() => setPaused(!paused)}>{paused ? "Resume" : "Pause"}</button>
          <button className={button} onClick={save}>Export</button>
          <button className={button} onClick={() => ui.copy(text(), `Copied ${shown.length} line(s)`)}>Copy</button>
          <button className={button} title="Clears this view only; the server keeps its logs" onClick={() => (setPicked(null), setHidden(new Set(lines.map(key))))}>Clear</button>
        </div>
      </div>

      <div className="px-6 md:px-8 py-2.5 b-b flex items-center justify-between gap-3 flex-wrap shrink-0" style={{ background: "var(--bg-subtle)" }}>
        <div className="flex items-center gap-2 flex-wrap flex-1 min-w-0">
          <input type="text" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search logs, request id, endpoint..." className="h-[28px] flex-1 min-w-[220px] max-w-[440px]" />
          <Pill on={lvl === "all"} label="All" count={mine.length} onClick={() => setLvl("all")} />
          <Pill on={lvl === "INFO"} label="Info" count={count("INFO")} onClick={() => setLvl("INFO")} />
          <Pill on={lvl === "WARN"} label="Warn" count={count("WARN")} dot="var(--warn)" onClick={() => setLvl("WARN")} />
          <Pill on={lvl === "ERR"} label="Err" count={count("ERR")} dot="var(--err)" onClick={() => setLvl("ERR")} />
        </div>
        <div className="flex items-center gap-3">
          <button className="text-[11.5px] bg-transparent border-0 p-0 cursor-pointer hover:underline" style={{ color: "var(--ink-mut)" }} onClick={() => setWrap(!wrap)}>Wrap: {wrap ? "On" : "Off"}</button>
          <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{shown.length} events</span>
        </div>
      </div>

      {shown.length > 0 && (
        <div className="px-6 md:px-8 py-2 b-b flex items-center gap-4 shrink-0">
          <span className="mono text-[10px] hidden sm:inline" style={{ color: "var(--ink-mut)" }}>{shown[0].ts}</span>
          <div className="flex-1 flex items-center gap-[3px] h-[22px]" aria-hidden="true">
            {bars.map((slice, i) => {
              const worst = slice.some((l) => l.lvl === "ERR") ? "ERR" : slice.some((l) => l.lvl === "WARN") ? "WARN" : "INFO"
              return <button key={i} tabIndex={-1} className="flex-1 h-full border-0 p-0 rounded-[2px] cursor-pointer" style={{ background: worst === "INFO" ? "var(--line-strong)" : LEVEL[worst] }} onClick={() => setPicked(key(slice[0]))} />
            })}
          </div>
          <span className="mono text-[10px] hidden sm:inline" style={{ color: "var(--ink-mut)" }}>{shown.at(-1)!.ts}</span>
        </div>
      )}

      <div className="flex-1 min-h-0 grid grid-cols-1 xl:grid-cols-12">
        <div ref={box} className={`${chosen ? "xl:col-span-8" : "xl:col-span-12"} overflow-auto min-h-0`}>
          {note && <div className="px-8 py-3 text-[12px]" style={{ color: "var(--ink-mut)" }}>{note}</div>}
          <table className="w-full text-left border-collapse mono text-[11.5px]">
            <thead className="sticky top-0 z-10" style={{ background: "var(--bg-canvas)" }}>
              <tr className="b-b text-[10.5px] font-sans" style={{ color: "var(--ink-mut)" }}>
                <th className="py-2 pl-6 md:pl-8 pr-3 font-medium w-[130px]">Time</th>
                <th className="py-2 px-2.5 font-medium w-[70px]">Source</th>
                <th className="py-2 px-2.5 font-medium w-[56px]">Level</th>
                <th className="py-2 px-3 font-medium">Event</th>
                <th className="py-2 pl-3 pr-6 md:pr-8 font-medium text-right hidden md:table-cell">Tags</th>
              </tr>
            </thead>
            <tbody className="divide-y">
              {shown.map((l, i) => (
                <tr key={i} className={`row-hover cursor-pointer align-top ${picked === key(l) ? "row-selected" : ""}`}
                  style={{ boxShadow: l.lvl === "INFO" ? undefined : `inset 2px 0 0 ${LEVEL[l.lvl]}`, background: l.lvl === "ERR" ? "var(--err-soft)" : undefined }}
                  onClick={() => setPicked(picked === key(l) ? null : key(l))}>
                  <td className="py-1.5 pl-6 md:pl-8 pr-3 whitespace-nowrap text-[11px]" style={{ color: "var(--ink-mut)" }}>{l.ts}</td>
                  <td className="py-1.5 px-2.5 text-[11px]" style={{ color: COLOR[l.src] }}>{named(l.src)}</td>
                  <td className="py-1.5 px-2.5 text-[10.5px] font-semibold" style={{ color: LEVEL[l.lvl] }}>{l.lvl}</td>
                  <td className={`py-1.5 px-3 leading-[1.55] ${wrap ? "break-all" : "truncate max-w-[1px] w-full"}`}>{l.msg}</td>
                  <td className="py-1.5 pl-3 pr-6 md:pr-8 whitespace-nowrap text-right hidden md:table-cell">
                    {tags(l.msg).map((t) => <span key={t} className="ml-1 text-[10px] px-1.5 py-0.5 rounded" style={{ color: "var(--ink-sec)", background: "var(--bg-hover)" }}>{t}</span>)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {!shown.length && !note && <div className="py-16 text-center text-[12.5px]" style={{ color: "var(--ink-mut)" }}>No log lines match.</div>}
        </div>
        {chosen && (
          <Inspector place={`${at + 1}/${shown.length}`} onClose={() => setPicked(null)} onStep={(by) => setPicked(key(shown[Math.max(0, Math.min(shown.length - 1, at + by))]))}
            head={<span className="mono text-[11px] font-semibold" style={{ color: LEVEL[chosen.lvl] }}>{chosen.lvl}</span>}
            rows={[["Time", chosen.ts], ["Source", named(chosen.src)]]}>
            <pre className="m-0 p-3 rounded-[6px] b-all mono text-[11.5px] leading-[1.6] whitespace-pre-wrap break-all" style={{ background: "var(--bg-canvas)" }}>{chosen.msg}</pre>
            <button className="btn btn-sm self-start" onClick={() => ui.copy(chosen.msg, "Copied line")}>Copy</button>
          </Inspector>
        )}
      </div>
    </div>
  )
}
