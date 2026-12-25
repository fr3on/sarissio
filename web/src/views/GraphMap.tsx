import { useEffect, useRef, useState } from "react"
import { count } from "@/lib/format"
import { Empty } from "@/components/bits"
import { colorOf, nameOf, projectOf, type Chat } from "@/lib/chats"
import { navigate, to } from "@/lib/router"
import type { Ui } from "@/App"

const PROJECTS = 12
const DOTS = 14
const MORE = 90
/** A phone is tall and narrow, so the ring is too, with fewer dots on each project. */
function useNarrow() {
  const media = matchMedia("(max-width: 700px)")
  const [narrow, setNarrow] = useState(media.matches)
  useEffect(() => {
    const change = () => setNarrow(media.matches)
    media.addEventListener("change", change)
    return () => media.removeEventListener("change", change)
  }, [])
  return narrow
}

const radius = (records: number) => Math.min(12, 3.5 + Math.sqrt(records) / 9)

/** The pool in the middle, the largest projects around it, each with its sessions as dots. */
export function GraphMap({ chats, error, ui }: { chats: Chat[]; error: string; ui: Ui }) {
  const [focus, setFocus] = useState("")
  const [picked, setPicked] = useState("")
  const [failed, setFailed] = useState(false)
  const [query, setQuery] = useState("")
  const [view, setView] = useState({ x: 0, y: 0, k: 1 })
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null)
  const fingers = useRef(new Map<number, { x: number; y: number }>())
  const narrow = useNarrow()
  const [width, rx, ry] = narrow ? [500, 150, 300] : [1160, 300, 250]

  const wanted = query.trim().toLowerCase()
  const hit = (c: Chat) => (!failed || c.errors > 0) && `${nameOf(c)} ${projectOf(c)}`.toLowerCase().includes(wanted)
  const groups = [...Map.groupBy(chats, projectOf)].sort((a, b) => b[1].length - a[1].length)
  const nodes = groups.slice(0, PROJECTS).map(([name, list], i, all) => {
    const angle = (i / all.length) * Math.PI * 2 - Math.PI / 2
    const x = Math.cos(angle) * rx
    const y = Math.sin(angle) * ry
    // While searching, the matches are shown even when they are not among the largest.
    const dots = list.filter((c) => !wanted || hit(c)).sort((a, b) => b.records - a.records).slice(0, focus === name ? MORE : narrow ? 6 : DOTS)
    return {
      name, x, y, total: list.length,
      dots: dots.map((c, n) => ({ c, x: x + Math.cos(n * 2.4) * (34 + Math.sqrt(n) * 15), y: y + Math.sin(n * 2.4) * (34 + Math.sqrt(n) * 15) })),
    }
  })
  const selected = chats.find((c) => c.id === picked)
  const listed = chats.filter((c) => (!focus || projectOf(c) === focus) && hit(c) && c.errors).sort((a, b) => b.errors - a.errors).slice(0, 8)
  const zoom = (by: number) => setView((v) => ({ ...v, k: Math.min(4, Math.max(0.4, v.k * by)) }))
  const click = (run: () => void) => () => void (!drag.current?.moved && run())

  return (
    <div className="gmap">
      <div className="px-6 py-3 b-b flex items-center gap-2 flex-wrap">
        <h1 className="text-[16px] font-semibold m-0 mr-2">Graph map</h1>
        <button className="btn btn-sm" onClick={() => navigate(to("pool"))}>Table</button>
        <input type="text" dir="auto" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Find a project or session…" aria-label="Find on the map" className="w-[220px]" />
        <button className={`btn btn-sm ${failed ? "btn-primary" : ""}`} aria-pressed={failed} onClick={() => setFailed(!failed)}>Only failures</button>
        <span className="flex-1" />
        <span className="gmap-key mono text-[10.5px] flex items-center gap-3 flex-wrap" style={{ color: "var(--ink-mut)" }}>
          {[...new Set(chats.map((c) => c.source))].map((s) => <span key={s} className="inline-flex items-center gap-1.5"><span className="dot" style={{ width: 8, height: 8, background: colorOf(s) }} />{s}</span>)}
          <span>red ring = failures · size = records</span>
          {groups.length > PROJECTS && <span>{PROJECTS} largest of {groups.length} projects</span>}
        </span>
      </div>
      {error && <Empty title={error} tone="var(--err)" />}
      <div className="gmap-stage">
        <svg
          viewBox={narrow ? "-250 -400 500 880" : "-440 -380 1160 760"}
          onWheel={(e) => zoom(e.deltaY < 0 ? 1.1 : 0.9)}
          onPointerDown={(e) => {
            fingers.current.set(e.pointerId, { x: e.clientX, y: e.clientY })
            drag.current = { x: e.clientX, y: e.clientY, moved: false }
          }}
          onPointerUp={(e) => {
            fingers.current.delete(e.pointerId)
            if (drag.current && !drag.current.moved) drag.current = null
          }}
          onPointerCancel={(e) => fingers.current.delete(e.pointerId)}
          onPointerLeave={(e) => {
            fingers.current.delete(e.pointerId)
            drag.current = null
          }}
          onPointerMove={(e) => {
            const d = drag.current
            if (!d || !e.buttons) return
            const before = fingers.current.get(e.pointerId)
            fingers.current.set(e.pointerId, { x: e.clientX, y: e.clientY })
            const other = [...fingers.current].find(([id]) => id !== e.pointerId)?.[1]
            if (before && other) {
              // Two fingers: the change in their distance is the zoom.
              d.moved = true
              return zoom(Math.hypot(e.clientX - other.x, e.clientY - other.y) / (Math.hypot(before.x - other.x, before.y - other.y) || 1))
            }
            const scale = width / e.currentTarget.clientWidth
            const dx = e.clientX - d.x
            const dy = e.clientY - d.y
            if (!d.moved && Math.hypot(dx, dy) < 4) return
            drag.current = { x: e.clientX, y: e.clientY, moved: true }
            setView((v) => ({ ...v, x: v.x + dx * scale, y: v.y + dy * scale }))
          }}
        >
          <g transform={`translate(${view.x} ${view.y}) scale(${view.k})`}>
            {nodes.map((p) => (
              <g key={p.name} opacity={focus && focus !== p.name ? 0.15 : 1}>
                <line x1="0" y1="0" x2={p.x} y2={p.y} stroke="var(--line-strong)" strokeWidth={Math.min(5, 1 + p.total / 12)} />
                {p.dots.map((d) => (
                  <g key={d.c.id} className="gmap-node" opacity={hit(d.c) ? 1 : 0.12} onClick={click(() => setPicked(d.c.id))}>
                    <title>{`${nameOf(d.c)} · ${count(d.c.records)} records${d.c.errors ? ` · ${count(d.c.errors)} failed` : ""}`}</title>
                    <line x1={p.x} y1={p.y} x2={d.x} y2={d.y} stroke="var(--line)" />
                    <circle cx={d.x} cy={d.y} r={radius(d.c.records)} fill={colorOf(d.c.source)} />
                    {d.c.errors > 0 && <circle cx={d.x} cy={d.y} r={radius(d.c.records) + 2.5} fill="none" stroke="var(--err)" strokeWidth="1.8" />}
                    {picked === d.c.id && <circle cx={d.x} cy={d.y} r={radius(d.c.records) + 6} fill="none" stroke="var(--ink)" strokeWidth="1.5" />}
                  </g>
                ))}
                <g className="gmap-node" onClick={click(() => (setFocus(focus === p.name ? "" : p.name), setPicked("")))}>
                  <rect x={p.x - 56} y={p.y - 13} width="112" height="26" rx="13" fill={focus === p.name ? "var(--ink)" : "var(--bg-canvas)"} stroke="var(--line-strong)" />
                  <text x={p.x} y={p.y + 4} textAnchor="middle" fontSize="11.5" fontWeight="600" fill={focus === p.name ? "var(--bg-canvas)" : "var(--ink)"}>{p.name.length > 16 ? `${p.name.slice(0, 15)}…` : p.name}</text>
                </g>
              </g>
            ))}
            <g className="gmap-node" onClick={click(() => (setFocus(""), setPicked("")))}>
              <circle r="46" fill="var(--ink)" />
              <text textAnchor="middle" fontSize="19" fontWeight="700" fill="var(--bg-canvas)">{count(chats.length)}</text>
              <text y="15" textAnchor="middle" fontSize="9.5" fill="var(--bg-canvas)">sessions</text>
            </g>
          </g>
        </svg>
        <div className={`gmap-side ${selected || focus ? "" : "idle"}`}>
          {selected ? (
            <>
              <div className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{projectOf(selected)} · {selected.source}</div>
              <h2 dir="auto" className="text-[14px] font-semibold my-1.5">{nameOf(selected)}</h2>
              <div className="mono text-[11px]">{count(selected.records)} records · <span style={{ color: selected.errors ? "var(--err)" : undefined }}>{count(selected.errors)} failed</span> · {selected.date}</div>
              <button className="btn btn-primary w-full mt-3" onClick={() => ui.openChat(selected.id)}>Open transcript</button>
              <button className="btn btn-sm w-full mt-2" onClick={() => setPicked("")}>Back to the list</button>
            </>
          ) : (
            <>
              <div className="mono text-[10.5px] uppercase" style={{ color: "var(--ink-mut)" }}>{focus || "All projects"}</div>
              <h2 className="text-[13.5px] font-semibold my-1">Most failures</h2>
              {listed.map((c) => (
                <button key={c.id} type="button" className="gmap-row" onClick={() => setPicked(c.id)}>
                  <span className="min-w-0"><span dir="auto" className="block truncate">{nameOf(c)}</span><span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{projectOf(c)}</span></span>
                  <span className="mono" style={{ color: "var(--err)" }}>{c.errors}</span>
                </button>
              ))}
              {!listed.length && <div style={{ color: "var(--ink-mut)" }}>Nothing with failures here.</div>}
              {focus && <button className="btn btn-sm w-full mt-3" onClick={() => navigate(to("pool", focus))}>Open in the table</button>}
            </>
          )}
        </div>
        <div className="gmap-zoom">
          <button className="btn btn-sm" aria-label="Zoom in" onClick={() => zoom(1.25)}>+</button>
          <button className="btn btn-sm" aria-label="Zoom out" onClick={() => zoom(0.8)}>−</button>
          <button className="btn btn-sm" onClick={() => setView({ x: 0, y: 0, k: 1 })}>Reset</button>
        </div>
      </div>
    </div>
  )
}
