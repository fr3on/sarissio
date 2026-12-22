import { useState } from "react"
import { Composition, Empty, Label, Seg, Strand } from "@/components/bits"
import { colorOf, KINDS, nameOf, projectOf, type Chat } from "@/lib/chats"
import type { Ui } from "@/App"

/** Sources on the left, the pool in the middle, projects on the right. */
function Flow({ chats, source, project, pickSource, pickProject }: { chats: Chat[]; source: string; project: string; pickSource: (s: string) => void; pickProject: (p: string) => void }) {
  const count = (key: (c: Chat) => string) => [...chats.reduce((m, c) => m.set(key(c), (m.get(key(c)) ?? 0) + 1), new Map<string, number>())].sort((a, b) => b[1] - a[1])
  const left = count((c) => c.source)
  const right = count(projectOf).slice(0, 8)
  const height = Math.max(left.length, right.length, 3) * 34 + 30
  const y = (i: number, n: number) => 24 + ((height - 24) / n) * (i + 0.5)
  const node = (x: number, at: number, name: string, n: number, color: string, on: boolean, pick: () => void) => (
    <g key={name} className="cursor-pointer" onClick={pick}>
      <rect x={x} y={at - 13} width="190" height="26" rx="6" fill="var(--bg-canvas)" stroke={on ? "var(--accent)" : "var(--line)"} />
      <circle cx={x + 12} cy={at} r="3" fill={color} />
      <text x={x + 22} y={at + 4} fontSize="11" fill="var(--ink)">{name.length > 22 ? `${name.slice(0, 21)}…` : name}</text>
      <text x={x + 180} y={at + 4} fontSize="10" textAnchor="end" fill="var(--ink-mut)">{n}</text>
    </g>
  )
  const mid = (height + 24) / 2
  return (
    <svg viewBox={`0 0 760 ${height}`} className="w-full rounded-[8px] b-all shrink-0" style={{ background: "var(--bg-subtle)" }}>
      {["SOURCES", "SHARED POOL", "PROJECTS"].map((t, i) => <text key={t} x={[105, 380, 655][i]} y="16" textAnchor="middle" fontSize="9.5" letterSpacing="0.6" fill="var(--ink-mut)">{t}</text>)}
      {left.map(([s], i) => <path key={s} d={`M200 ${y(i, left.length)} C260 ${y(i, left.length)} 260 ${mid} 315 ${mid}`} fill="none" stroke={colorOf(s)} strokeWidth="1.3" opacity="0.6" />)}
      {right.map(([p], i) => <path key={p} d={`M445 ${mid} C500 ${mid} 500 ${y(i, right.length)} 560 ${y(i, right.length)}`} fill="none" stroke="var(--line-strong)" strokeWidth="1.3" />)}
      <rect x="315" y={mid - 30} width="130" height="60" rx="8" fill="var(--bg-canvas)" stroke="var(--line-strong)" />
      <text x="380" y={mid + 3} textAnchor="middle" fontSize="20" fontWeight="600" fill="var(--ink)">{chats.length}</text>
      <text x="380" y={mid + 20} textAnchor="middle" fontSize="9.5" fill="var(--ink-mut)">searchable by agents</text>
      {left.map(([s, n], i) => node(10, y(i, left.length), s, n, colorOf(s), source === s, () => pickSource(source === s ? "all" : s)))}
      {right.map(([p, n], i) => node(560, y(i, right.length), p, n, "var(--ink-mut)", project === p, () => pickProject(project === p ? "all" : p)))}
    </svg>
  )
}

export function Pool({ chats, error, project, setProject, ui }: { chats: Chat[]; error: string; project: string; setProject: (p: string) => void; ui: Ui }) {
  const [only, setOnly] = useState<"all" | "failed">("all")
  const [source, setSource] = useState("all")
  const [picked, setPicked] = useState("")
  const shown = chats.filter((c) => (only === "all" || c.errors) && (source === "all" || c.source === source) && (project === "all" || projectOf(c) === project))
  const groups = Object.entries(Object.groupBy(shown, projectOf)) as [string, Chat[]][]
  const selected = shown.find((c) => c.id === picked) ?? shown[0]
  const records = (list: Chat[]) => list.reduce((s, c) => s + c.records, 0)

  return (
    <div className="flex flex-col h-full">
      <div className="px-7 py-3 b-b flex items-center justify-between gap-3 flex-wrap shrink-0" style={{ background: "var(--bg-subtle)" }}>
        <div className="flex items-center gap-3 flex-wrap">
          <span className="text-[13px] font-semibold">Shared Data Pool</span>
          <Seg value={only} onChange={setOnly} options={[["all", `All (${chats.length})`], ["failed", `Failures (${chats.filter((c) => c.errors).length})`]]} />
        </div>
        <div className="flex items-center gap-3 flex-wrap mono text-[11px]">
          <span style={{ color: "var(--ink-mut)" }}>{shown.length} sessions · {records(shown)} records</span>
          <button className="btn btn-sm" onClick={() => ui.settings("import")}>Import</button>
        </div>
      </div>
      <div className="px-7 py-2 b-b flex items-center justify-between gap-3 flex-wrap shrink-0">
        <div className="flex items-center gap-1.5 flex-wrap">
          {["all", ...new Set(chats.map((c) => c.source))].map((s) => (
            <button key={s} className={`btn btn-sm ${source === s ? "btn-primary" : ""}`} onClick={() => setSource(s)}>
              {s !== "all" && <span className="dot" style={{ width: 6, height: 6, background: source === s ? "var(--bg-canvas)" : colorOf(s) }} />}
              {s === "all" ? "All sources" : s}
            </button>
          ))}
          {project !== "all" && <button className="btn btn-sm mono" onClick={() => setProject("all")}>{project} ×</button>}
        </div>
        <div className="hidden lg:flex items-center gap-3 mono text-[10px]" style={{ color: "var(--ink-mut)" }}>
          {KINDS.map(([kind, label, color]) => <span key={kind} className="inline-flex items-center gap-1"><span className="w-[6px] h-[6px] rounded-[1px]" style={{ background: color }} />{label}</span>)}
        </div>
      </div>
      <div className="map-split">
        <div className="overflow-auto p-6 flex flex-col gap-6">
          {error && <Empty title={error} tone="var(--err)" />}
          <Flow chats={shown} source={source} project={project} pickSource={setSource} pickProject={setProject} />
          {!groups.length && <Empty title="No sessions match" />}
          {groups.map(([name, list]) => (
            <section key={name}>
              <div className="flex items-center justify-between b-b pb-2 mb-2 gap-2">
                <span className="mono text-[12.5px] font-semibold">{name}</span>
                <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{list.length} sess · {records(list)} records</span>
              </div>
              <div className="flex flex-col divide-y divide-[var(--line)]">
                {list.map((c) => (
                  <div key={c.id} className={`py-2.5 px-2.5 rounded-[6px] flex items-center justify-between gap-4 flex-wrap row-hover ${selected?.id === c.id ? "row-selected" : ""}`} onClick={() => setPicked(c.id)}>
                    <div className="min-w-[200px] flex-1">
                      <div className="flex items-center gap-2 min-w-0">
                        <span className="dot" style={{ width: 6, height: 6, background: c.errors ? "var(--err)" : colorOf(c.source) }} />
                        <span dir="auto" className="text-[12.5px] font-medium truncate">{nameOf(c)}</span>
                      </div>
                      <div className="mono text-[10.5px] pl-[14px] mt-0.5" style={{ color: "var(--ink-mut)" }}>{c.source} · {c.records} records</div>
                    </div>
                    <div className="max-w-[45%] overflow-hidden"><Strand chat={c} width={4} /></div>
                  </div>
                ))}
              </div>
            </section>
          ))}
        </div>
        <aside className="b-l p-5 overflow-auto" style={{ background: "var(--bg-subtle)" }}>
          {!selected ? <span style={{ color: "var(--ink-mut)" }}>Select a session.</span> : (
            <div>
              <Label>Pool record · Session DNA</Label>
              <div dir="auto" className="text-[15px] font-semibold leading-snug mt-1">{nameOf(selected)}</div>
              <div className="my-4 p-3 rounded-[6px] b-all overflow-x-auto" style={{ background: "var(--bg-canvas)" }}>
                <Strand chat={selected} height={42} width={5} onPick={ui.openChat} />
              </div>
              <Composition chat={selected} />
              <div className="divide-y divide-[var(--line)] mt-5 text-[12px]">
                {[["Source", selected.source], ["Project", projectOf(selected)], ["Records", selected.records], ["Failures", selected.errors], ["Subagent logs", selected.subagents], ["Date", selected.date]].map(([name, value]) => (
                  <div key={name} className="flex justify-between gap-3 py-2"><span style={{ color: "var(--ink-mut)" }}>{name}</span><span className="mono truncate">{value}</span></div>
                ))}
              </div>
              <button className="btn btn-primary w-full mt-5" onClick={() => ui.openChat(selected.id)}>Open Transcript</button>
            </div>
          )}
        </aside>
      </div>
    </div>
  )
}
