import { useEffect, useState } from "react"
import { Empty } from "@/components/bits"
import { Markdown } from "@/components/Markdown"
import { call, type Transcript } from "@/lib/api"
import { colorOf, nameOf, projectOf, type Chat } from "@/lib/chats"
import { navigate, to } from "@/lib/router"
import type { Ui } from "@/App"

type Sort = "title" | "project" | "records" | "errors" | "date"
const PAGE = 30

/** The chat from start to end in 36 bars. Only the worst stretches are red, so long chats do not turn red all over. */
function Bars({ chat, height = 22 }: { chat: Chat; height?: number }) {
  const size = Math.max(1, Math.ceil(chat.dna.length / 36))
  const parts = Array.from({ length: Math.ceil(chat.dna.length / size) }, (_, i) => chat.dna.slice(i * size, (i + 1) * size))
  const weigh = (p: Chat["dna"]) => p.reduce((n, m) => n + m[1], 0) / size
  const failed = (p: Chat["dna"]) => p.filter((m) => m[0] === "e").length
  const worst = Math.max(1, ...parts.map(failed))
  return (
    <span className="bars" style={{ height }} aria-hidden>
      {parts.map((p, i) => (
        <i key={i} className={failed(p) >= worst * 0.6 ? "bad" : ""} style={{ height: Math.max(3, weigh(p) * height) }} />
      ))}
    </span>
  )
}

const split = (list: Chat[]) => {
  const failed = list.filter((c) => c.errors).length
  return { failed, clean: list.length - failed }
}

function Graphs({ chats, day, project, pickDay, pickProject }: { chats: Chat[]; day: string; project: string; pickDay: (d: string) => void; pickProject: (p: string) => void }) {
  const days = [...new Set(chats.map((c) => c.date.slice(0, 10)))].sort().slice(-10)
  const perDay = days.map((d) => ({ d, ...split(chats.filter((c) => c.date.startsWith(d) && (project === "all" || projectOf(c) === project))) }))
  const names = [...Map.groupBy(chats, projectOf)].sort((a, b) => b[1].length - a[1].length).slice(0, 6)
  const perProject = names.map(([p, list]) => ({ p, ...split(list.filter((c) => !day || c.date.startsWith(day))) }))
  const top = Math.max(1, ...perDay.map((x) => x.failed + x.clean))
  const most = Math.max(1, ...perProject.map((x) => x.failed + x.clean))
  return (
    <div className="pool-graphs">
      <div className="pool-graph">
        <h3>Sessions per day<span><i style={{ background: "var(--err)" }} />with failures</span><span><i style={{ background: "var(--line-strong)" }} />clean</span></h3>
        <div className="pool-days">
          {perDay.map((x) => (
            <button key={x.d} type="button" className={day === x.d ? "on" : ""} title={`${x.d}: ${x.failed + x.clean} sessions, ${x.failed} with failures`} onClick={() => pickDay(day === x.d ? "" : x.d)}>
              <em>{x.failed + x.clean}</em>
              <b style={{ height: (x.failed / top) * 76, background: "var(--err)" }} />
              <b style={{ height: (x.clean / top) * 76, background: "var(--line-strong)" }} />
              <em>{x.d.slice(5)}</em>
            </button>
          ))}
        </div>
      </div>
      <div className="pool-graph">
        <h3>By project<span>click to filter</span></h3>
        {perProject.map((x) => (
          <button key={x.p} type="button" className={`pool-bar ${project === x.p ? "on" : ""}`} title={`${x.failed} with failures, ${x.clean} clean`} onClick={() => pickProject(project === x.p ? "all" : x.p)}>
            <span>{x.p}</span>
            <span>
              <b style={{ width: `${(100 * x.failed) / most}%`, background: "var(--err)" }} />
              <b style={{ width: `${(100 * x.clean) / most}%`, background: "var(--line-strong)" }} />
            </span>
            <em>{x.failed + x.clean}</em>
          </button>
        ))}
      </div>
    </div>
  )
}

/** A menu of a hundred projects is no use without typing, so this one narrows as you type. */
function ProjectPicker({ projects, value, pick }: { projects: [string, number][]; value: string; pick: (p: string) => void }) {
  const [text, setText] = useState("")
  const [open, setOpen] = useState(false)
  const [at, setAt] = useState(0)
  const wanted = text.trim().toLowerCase()
  // Names that start with what was typed come before names that only contain it.
  const found = projects
    .filter(([p]) => p.toLowerCase().includes(wanted))
    .sort((a, b) => Number(!a[0].toLowerCase().startsWith(wanted)) - Number(!b[0].toLowerCase().startsWith(wanted)))
  const choose = (p: string) => {
    pick(p)
    setText("")
    setOpen(false)
    ;(document.activeElement as HTMLElement | null)?.blur()
  }
  const move = (by: number) => {
    const next = Math.max(0, Math.min(found.length - 1, at + by))
    setAt(next)
    document.getElementById(`pick-${next}`)?.scrollIntoView({ block: "nearest" })
  }
  return (
    <div className="pool-pick">
      <input
        type="text" dir="auto" role="combobox" aria-expanded={open} aria-controls="pick-list" aria-autocomplete="list" aria-label="Find a project"
        aria-activedescendant={open && found[at] ? `pick-${at}` : undefined}
        placeholder={`Find in ${projects.length} projects…`} value={open ? text : value === "all" ? "" : value}
        onFocus={() => (setOpen(true), setAt(0))}
        onBlur={() => (setOpen(false), setText(""))}
        onChange={(e) => (setText(e.target.value), setAt(0), setOpen(true))}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault()
            move(e.key === "ArrowDown" ? 1 : -1)
          } else if (e.key === "Enter" && open && found[at]) choose(found[at][0])
          else if (e.key === "Escape") e.currentTarget.blur()
        }}
      />
      {open && (
        <div id="pick-list" role="listbox" className="pool-pick-list">
          {found.map(([p, n], i) => (
            // mousedown, not click: the input's blur would close the list first
            <div key={p} id={`pick-${i}`} role="option" aria-selected={i === at} onMouseDown={(e) => e.preventDefault()} onClick={() => choose(p)} onMouseMove={() => setAt(i)}>
              <span dir="auto">{p}</span>
              <span>{n}</span>
            </div>
          ))}
          {!found.length && <p>No project matches.</p>}
        </div>
      )}
    </div>
  )
}

/** The first thing asked and the last thing answered, read around those records. */
function useEnds(chat?: Chat) {
  const first = chat?.dna.find((m) => m[0] === "u")?.[2]
  const last = chat?.dna.findLast((m) => m[0] === "a")?.[2]
  const [ends, setEnds] = useState<{ id?: string; first?: string; last?: string }>({})
  useEffect(() => {
    let stale = false
    const read = async (id?: string) => (id ? (await call<Transcript>("read", { id })).rows?.find((r) => r.id === id)?.text : undefined)
    Promise.all([read(first), read(last)]).then(([a, b]) => !stale && setEnds({ id: chat?.id, first: a, last: b }))
    return () => void (stale = true)
  }, [chat?.id])
  return ends.id === chat?.id ? ends : {}
}

function Peek({ chat, close, open }: { chat: Chat; close: () => void; open: () => void }) {
  const ends = useEnds(chat)
  return (
    <aside className="pool-peek">
      <div className="flex justify-between items-center gap-2 mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>
        <span className="truncate">{projectOf(chat)} · {chat.source} · {chat.date}</span>
        <button className="btn btn-sm" onClick={close} aria-label="Close">✕</button>
      </div>
      <h2 dir="auto" className="text-[16px] font-semibold leading-snug my-2">{nameOf(chat)}</h2>
      <Bars chat={chat} height={46} />
      <div className="pool-nums">
        {([["records", chat.records], ["failed", chat.errors], ["subagents", chat.subagents]] as const).map(([name, n]) => (
          <div key={name}><strong style={{ color: name === "failed" && n ? "var(--err)" : undefined }}>{n}</strong><span>{name}</span></div>
        ))}
      </div>
      {([["First prompt", ends.first], ["Last answer", ends.last]] as const).map(([label, text]) =>
        text ? (
          <div key={label} className={label === "Last answer" ? "pool-answer" : "shrink-0"}>
            <div className="mono text-[10.5px] uppercase tracking-[0.06em] mt-3" style={{ color: "var(--ink-mut)" }}>{label}</div>
            <div dir="auto" className="pool-said">{label === "Last answer" ? <Markdown text={text} /> : text.slice(0, 600)}</div>
          </div>
        ) : null,
      )}
      <button className="btn btn-primary w-full mt-4" onClick={open}>Open transcript</button>
    </aside>
  )
}

export function Pool({ chats, error, project, setProject, ui }: { chats: Chat[]; error: string; project: string; setProject: (p: string) => void; ui: Ui }) {
  const [query, setQuery] = useState("")
  const [status, setStatus] = useState<"all" | "failed" | "clean">("all")
  const [source, setSource] = useState("all")
  const [day, setDay] = useState("")
  const [sort, setSort] = useState<{ by: Sort; up: boolean }>({ by: "date", up: false })
  const [picked, setPicked] = useState("")
  const [max, setMax] = useState(PAGE)

  const wanted = query.trim().toLowerCase()
  const value = (c: Chat) => ({ title: nameOf(c).toLowerCase(), project: projectOf(c).toLowerCase(), records: c.records, errors: c.errors / (c.records || 1), date: c.date })[sort.by]
  const list = chats
    .filter((c) => (status === "all" || (status === "failed") === c.errors > 0) && (source === "all" || c.source === source) && (project === "all" || projectOf(c) === project))
    .filter((c) => (!day || c.date.startsWith(day)) && `${nameOf(c)} ${projectOf(c)}`.toLowerCase().includes(wanted))
    .sort((a, b) => (value(a) < value(b) ? -1 : value(a) > value(b) ? 1 : 0) * (sort.up ? 1 : -1))
  const shown = list.slice(0, max)
  const selected = chats.find((c) => c.id === picked)
  const projects = [...Map.groupBy(chats, projectOf)].sort((a, b) => b[1].length - a[1].length)
  const chips = projects.slice(0, 8)

  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement).closest("input,select,textarea")
      if (e.key === "/" && !typing) {
        e.preventDefault()
        document.getElementById("pool-filter")?.focus()
      } else if (e.key === "Escape") setPicked("")
      else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && !typing && shown.length) {
        e.preventDefault()
        const at = shown.findIndex((c) => c.id === picked) + (e.key === "ArrowDown" ? 1 : -1)
        const next = shown[Math.max(0, Math.min(shown.length - 1, at))]
        setPicked(next.id)
        document.querySelector(`[data-row="${next.id}"]`)?.scrollIntoView({ block: "nearest" })
      } else if (e.key === "Enter" && picked && !typing) ui.openChat(picked)
    }
    addEventListener("keydown", keys)
    return () => removeEventListener("keydown", keys)
  })

  const head = (by: Sort, label: string, right = false) => (
    <th className={`${right ? "r" : ""} ${sort.by === by ? "on" : ""}`} aria-sort={sort.by === by ? (sort.up ? "ascending" : "descending") : undefined}>
      <button type="button" onClick={() => setSort({ by, up: sort.by === by ? !sort.up : by === "title" || by === "project" })}>{label}{sort.by === by ? (sort.up ? " ↑" : " ↓") : ""}</button>
    </th>
  )
  let lastDay = ""

  return (
    <div className="pool">
      <div className="pool-head px-6 pt-4 flex items-baseline gap-3 flex-wrap">
        <h1 className="text-[18px] font-semibold m-0">Data pool</h1>
        <span className="mono text-[11px] flex-1" style={{ color: "var(--ink-mut)" }}>{chats.length} sessions · {chats.reduce((n, c) => n + c.records, 0).toLocaleString()} records · searchable by your agents</span>
        <button className="btn btn-sm" onClick={() => navigate(to("map"))}>Graph map</button>
        <button className="btn btn-sm" onClick={() => ui.settings("import")}>Import</button>
      </div>
      <div className="pool-tools px-6 py-3 flex items-center gap-2 flex-wrap">
        <input id="pool-filter" type="text" dir="auto" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Filter sessions…  ( / )" aria-label="Filter sessions" className="w-[240px]" />
        {(["all", "failed", "clean"] as const).map((s) => (
          <button key={s} className={`btn btn-sm ${status === s ? "btn-primary" : ""}`} onClick={() => setStatus(s)}>{s === "all" ? "All" : s === "failed" ? "With failures" : "Clean"}</button>
        ))}
        <div className="pool-sources" role="group" aria-label="Source">
          {["all", ...new Set(chats.map((c) => c.source))].map((name) => (
            <button key={name} type="button" className={source === name ? "on" : ""} aria-pressed={source === name} onClick={() => setSource(name)}>
              {name !== "all" && <i style={{ background: colorOf(name) }} />}
              {name === "all" ? "All sources" : name}
              <span>{name === "all" ? chats.length : chats.filter((c) => c.source === name).length}</span>
            </button>
          ))}
        </div>
        <select className="pool-sort" value={sort.by} onChange={(e) => setSort({ by: e.target.value as Sort, up: e.target.value === "title" || e.target.value === "project" })} aria-label="Sort by">
          <option value="date">Newest first</option>
          <option value="records">Most records</option>
          <option value="errors">Most failures</option>
          <option value="title">Title</option>
          <option value="project">Project</option>
        </select>
        {day && <button className="btn btn-sm mono" onClick={() => setDay("")}>{day} ×</button>}
        <span className="flex-1" />
        <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{shown.length} of {list.length} shown</span>
      </div>
      <div className="pool-projects px-6 pb-3 flex items-start gap-2 flex-wrap">
        <ProjectPicker projects={projects.map(([p, l]) => [p, l.length])} value={project} pick={setProject} />
        {project !== "all" && <button className="pool-chip on" onClick={() => setProject("all")}>{project} ×</button>}
      <div className="pool-chips flex gap-1.5 flex-wrap">
        <button className={`pool-chip ${project === "all" ? "on" : ""}`} onClick={() => setProject("all")}>All projects</button>
        {chips.map(([p, l]) => <button key={p} className={`pool-chip ${project === p ? "on" : ""}`} onClick={() => setProject(p)}>{p}<span>{l.length}</span></button>)}
      </div>
      </div>
      {error && <Empty title={error} tone="var(--err)" />}
      <Graphs chats={source === "all" ? chats : chats.filter((c) => c.source === source)} day={day} project={project} pickDay={setDay} pickProject={setProject} />
      <table className="pool-table">
        <thead>
          <tr>{head("title", "Session")}{head("project", "Project")}<th>Activity</th>{head("records", "Records", true)}{head("errors", "Failed", true)}{head("date", "When", true)}</tr>
        </thead>
        <tbody>
          {shown.flatMap((c) => {
            const date = c.date.slice(0, 10)
            const group = sort.by === "date" && date !== lastDay ? <tr key={date} className="pool-day"><td colSpan={6}>{(lastDay = date)}</td></tr> : null
            return [
              group,
              <tr key={c.id} data-row={c.id} className={`pool-row ${picked === c.id ? "on" : ""}`} onClick={() => setPicked(c.id)} onDoubleClick={() => ui.openChat(c.id)}>
                <td>
                  <span className="dot mr-2" style={{ width: 7, height: 7, background: colorOf(c.source) }} />
                  <span dir="auto" className="font-medium">{nameOf(c)}</span>
                  {c.subagents > 0 && <span className="text-[11px] ml-1.5" style={{ color: "var(--ink-mut)" }}>+{c.subagents} subagents</span>}
                </td>
                <td><span className="pool-tag">{projectOf(c)}</span></td>
                <td><Bars chat={c} /></td>
                <td className="r mono">{c.records.toLocaleString()}</td>
                <td className="r mono">
                  {c.errors ? <span className="pool-rate"><span>{c.errors}</span><span><i style={{ width: `${Math.min(100, (800 * c.errors) / (c.records || 1))}%` }} /></span></span> : "—"}
                </td>
                <td className="r mono">{sort.by === "date" ? c.date.slice(11) : c.date.slice(5)}</td>
              </tr>,
            ]
          })}
        </tbody>
      </table>
      {!list.length && !error && <Empty title="No sessions match" />}
      {list.length > shown.length && <div className="px-6 py-3"><button className="btn btn-sm" onClick={() => setMax(max + PAGE)}>Show {PAGE} more</button></div>}
      {selected && <Peek chat={selected} close={() => setPicked("")} open={() => ui.openChat(selected.id)} />}
    </div>
  )
}
