import "./project.css"
import { useEffect, useState } from "react"
import { FolderOpen } from "lucide-react"
import { Empty } from "@/components/bits"
import { call } from "@/lib/api"
import { GENERAL, projectOf, type Chat } from "@/lib/chats"
import { count } from "@/lib/format"
import { navigate, to } from "@/lib/router"
import { Pager } from "@/views/Pager"

type Known = { name: string; kept: number; waiting: number; shared: boolean; about: string }
type Item = { name: string; sessions: number; last: string; days: number[]; known?: Known }
type Sort = "recent" | "sessions" | "review"

const DAY = 86_400_000
const BARS = 14
const SIZE = 30
const SORTS: [Sort, string][] = [["recent", "Recent"], ["sessions", "Most sessions"], ["review", "Needs review"]]

/** Whole days from a chat's date to today. */
const age = (date: string) => Math.round((new Date().setHours(0, 0, 0, 0) - new Date(`${date.slice(0, 10)}T00:00`).getTime()) / DAY)
const when = (date: string) => {
  const days = age(date)
  if (days <= 0) return "today"
  if (days === 1) return "yesterday"
  if (days < 7) return `${days} days ago`
  return new Date(`${date.slice(0, 10)}T00:00`).toLocaleDateString("en-GB", { day: "numeric", month: "short" })
}
const sessions = (n: number) => `${count(n)} ${n === 1 ? "session" : "sessions"}`

function Card({ item }: { item: Item }) {
  const most = Math.max(1, ...item.days)
  const { known } = item
  return (
    <a className="pr-card" href={to("project", item.name)}>
      <div className="pr-top">
        <h3>{item.name}</h3>
        {!!known?.waiting && <span className="todo">{known.waiting} to review</span>}
      </div>
      <p className={`pr-about ${known?.about ? "" : "empty"}`}>{known?.about.replaceAll("`", "") || (known?.kept ? `${known.kept} facts kept` : "Not read yet. Open it to read its chats.")}</p>
      <div className="pr-bars" title="Records per day, last two weeks" aria-hidden>
        {item.days.map((n, i) => <i key={i} className={n ? "" : "none"} style={{ height: n ? Math.max(4, (n / most) * 24) : 2 }} />)}
      </div>
      <div className="pr-foot"><span>{sessions(item.sessions)}</span><span>{when(item.last)}</span></div>
    </a>
  )
}

/** Every project that has chats: this week's as cards, the earlier ones as a short list. */
export function Projects({ chats }: { chats: Chat[] }) {
  const [known, setKnown] = useState<Known[]>([])
  const [filter, setFilter] = useState("")
  const [sort, setSort] = useState<Sort>("recent")
  const [page, setPage] = useState(0)
  useEffect(() => void call<{ projects: Known[] }>("known").then((r) => setKnown(r.projects ?? [])), [])

  const items: Item[] = [...Map.groupBy(chats, projectOf)].map(([name, list]) => {
    const days = Array<number>(BARS).fill(0)
    for (const c of list) {
      const old = age(c.date)
      if (old >= 0 && old < BARS) days[BARS - 1 - old] += c.records
    }
    return { name, sessions: list.length, last: list.reduce((d, c) => (c.date > d ? c.date : d), ""), days, known: known.find((k) => k.name === name) }
  })
  const order: Record<Sort, (a: Item, b: Item) => number> = {
    recent: (a, b) => b.last.localeCompare(a.last),
    sessions: (a, b) => b.sessions - a.sessions,
    review: (a, b) => (b.known?.waiting ?? 0) - (a.known?.waiting ?? 0) || b.last.localeCompare(a.last),
  }
  const shown = items.filter((i) => i.name.toLowerCase().includes(filter.trim().toLowerCase())).sort(order[sort])
  const fresh = shown.filter((i) => i.name !== GENERAL && age(i.last) < 7)
  const rest = shown.filter((i) => !fresh.includes(i)).sort((a, b) => Number(a.name === GENERAL) - Number(b.name === GENERAL))
  // A list that got shorter must not leave the page past its end.
  const at = Math.min(page, Math.max(0, Math.ceil(rest.length / SIZE) - 1))
  const listed = rest.slice(at * SIZE, (at + 1) * SIZE)

  if (!chats.length) return (
    <Empty title="No projects yet" icon={<FolderOpen size={20} />} action={<button className="btn btn-sm btn-primary" onClick={() => navigate(to("settings", "import"))}>Sync or import chats</button>}>
      Projects appear once your chats are synced or imported.
    </Empty>
  )
  return (
    <div className="project wide">
      <div className="pr-head">
        <h1>Projects</h1>
        <input type="text" className="filter" value={filter} onChange={(e) => { setFilter(e.target.value); setPage(0) }} placeholder="Find a project" aria-label="Find a project" />
        <div className="seg">
          {SORTS.map(([id, label]) => <button key={id} aria-pressed={sort === id} onClick={() => { setSort(id); setPage(0) }}>{label}</button>)}
        </div>
      </div>
      {!!fresh.length && (
        <>
          <h2 className="pr-title">Active this week</h2>
          <div className="pr-grid">{fresh.map((i) => <Card key={i.name} item={i} />)}</div>
        </>
      )}
      {!!listed.length && (
        <section className="earlier">
          <h2 className="pr-title">Earlier</h2>
          <div className="pr-list">
            {listed.map((i) => (
              <a key={i.name} className="pr-row" href={to("project", i.name)}>
                <b>{i.name}</b>
                {!!i.known?.waiting && <span className="todo">{i.known.waiting}</span>}
                <span title="Sessions">{count(i.sessions)}</span>
                <time>{when(i.last)}</time>
              </a>
            ))}
          </div>
          <Pager page={at} size={SIZE} total={rest.length} go={setPage} />
        </section>
      )}
      {!shown.length && <p className="note empty">No project matches.</p>}
    </div>
  )
}
