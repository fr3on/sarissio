import { Search as SearchIcon, FolderPlus } from "lucide-react"
import { useState } from "react"
import { useCard } from "@/lib/card"
import { projectOf, GENERAL, type Chat } from "@/lib/chats"
import { count, k } from "@/lib/format"
import { pref } from "@/lib/prefs"
import { to } from "@/lib/router"
import type { Status } from "@/lib/studio"
import { MENU, type Page } from "@/shell/pages"
import type { State } from "@/shell/state"

type Props = {
  page: Page
  project: string
  chats: Chat[]
  status: Status | null
  now: State
  search: () => void
  go: (page: Page) => void
  setProject: (name: string) => void
}

const GROUPS: [string, Page[]][] = [
  ["Console", ["overview", "requests", "logs", "search"]],
  ["Workspace", ["projects", "pool", "models", "settings"]],
]
const SHOWN = 8

/** The menu on the left: pages, projects and the cards. */
export function Rail({ page, project, chats, status, now, search, go, setProject }: Props) {
  const gpuCard = useCard()
  const [filter, setFilter] = useState("")
  const [failing, setFailing] = useState(false)
  const [all, setAll] = useState(false)
  // The projects worked in last come first.
  const groups = new Map<string, Chat[]>()
  for (const chat of chats) {
    const group = groups.get(projectOf(chat))
    if (group) group.push(chat)
    else groups.set(projectOf(chat), [chat])
  }
  const latest = (list: Chat[]) => list.reduce((date, c) => (c.date > date ? c.date : date), "")
  const projects = [...groups].sort((a, b) => Number(a[0] === GENERAL) - Number(b[0] === GENERAL) || latest(b[1]).localeCompare(latest(a[1])) || a[0].localeCompare(b[0]))
  const failed = (list: Chat[]) => list.some((c) => c.errors)
  const errors = projects.filter(([, list]) => failed(list)).length
  const term = filter.trim().toLowerCase()
  const matching = projects.filter(([name, list]) => name.toLowerCase().includes(term) && (!failing || failed(list)))
  const listed = all || term || failing ? matching : matching.slice(0, SHOWN)

  // Failed requests and flagged commands of the last hour, unless turned off in the profile.
  const lost = pref.get("alert-failed", "on") === "on" ? (status?.gateway?.recent ?? []).filter((r) => !r.ok && r.ago < 3600).length : 0
  const flagged = pref.get("alert-flagged", "on") === "on" ? (status?.gateway?.watched ?? []).filter((w) => w.flagged && w.ago < 3600).length : 0
  const active = status?.gateway?.active ?? []
  const loaded = status?.engine ? 1 + (status.models.some((m) => m.file === status.settings.second) ? 1 : 0) : 0
  const badge = (n: number, live?: boolean, title?: string, color?: string) => (n ? <span className={`nav-badge ${live ? "live" : ""}`} title={title} style={color ? { color } : undefined}>{count(n)}</span> : null)
  const badges = (id: Page) =>
    id === "requests" ? <span className="inline-flex gap-1">{badge(lost, false, "failed in the last hour", "var(--err)")}{badge(active.length, true, "running now")}</span>
    : id === "overview" ? badge(flagged, false, "commands flagged in the last hour", "var(--warn)")
    : id === "projects" ? badge(projects.length)
    : id === "models" ? badge(loaded, false, "loaded")
    : null

  const cards = status?.gpus?.length ? status.gpus : status?.gpu ? [{ ...status.gpu, name: null }] : []
  // Cards of one kind are counted: "2× R9700 · H100".
  const kinds = new Map<string, number>()
  cards.forEach((c, i) => {
    const kind = c.name?.replace(/^NVIDIA( GeForce)?( RTX)? /, "") ?? (i === 0 ? gpuCard.short : "GPU")
    kinds.set(kind, (kinds.get(kind) ?? 0) + 1)
  })
  const names = [...kinds].map(([kind, n]) => (n > 1 ? `${n}× ${kind}` : kind)).join(" · ")
  const temp = Math.max(0, ...cards.map((c) => c.temp ?? 0))
  const watts = cards.reduce((sum, c) => sum + (c.watts ?? 0), 0)
  const used = status?.engine?.kv_tokens_used ?? 0
  const total = status?.engine?.kv_tokens_total || 1
  const running = active.reduce((sum, r) => sum + r.context, 0)
  const scale = running > used && running ? used / running : 1
  const share = (tokens: number) => `${(100 * tokens) / total}%`
  const writing = active.filter((r) => r.writing).reduce((sum, r) => sum + r.context, 0) * scale
  const reading = active.filter((r) => !r.writing).reduce((sum, r) => sum + r.context, 0) * scale

  return (
    <aside id="left-rail" className="b-r">
      <button className="side-search max-[980px]:!hidden" type="button" onClick={search}>
        <span className="ss-l"><SearchIcon /><span>Search…</span></span>
        <span className="kbd">⌘K</span>
      </button>

      <nav id="rail-groups" className="flex flex-col gap-2 shrink-0" aria-label="Navigation">
        {GROUPS.map(([label, ids]) => (
          <div key={label} className="nav-group">
            <div className="side-lbl"><span>{label}</span></div>
            <div className="nav-list">
              {MENU.filter(([id]) => ids.includes(id)).map(([id, name, Icon]) => {
                const on = page === id || (page === "map" && id === "pool")
                return (
                  <a key={id} href={to(id)} className={`nav-item ${on ? "active" : ""}`} aria-current={on ? "page" : undefined}>
                    <span className="nav-l"><Icon size={14} strokeWidth={1.6} /><span>{name}</span></span>{badges(id)}
                  </a>
                )
              })}
            </div>
          </div>
        ))}
      </nav>

      {!projects.length && <div id="rail-projects" className="proj-section"><div className="side-lbl"><span>Projects</span></div><a href={to("settings", "import")} className="proj-empty"><FolderPlus size={16} /><span><b>Add your chats</b>Sync or import them, and your projects show up here.</span></a></div>}
      {!!projects.length && (
        <div id="rail-projects" className="proj-section">
          <div className="side-lbl"><span>Projects</span>{errors > 0 && <span style={{ color: "var(--err)" }}>{errors} {errors === 1 ? "error" : "errors"}</span>}</div>
          <div className="proj-tools">
            <div className="proj-filter-wrap">
              <SearchIcon />
              <input className="proj-filter" type="text" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Filter…" aria-label="Filter projects" />
            </div>
            <div className="proj-tabs" role="group" aria-label="Filter projects">
              <button type="button" className={failing ? "" : "active"} onClick={() => setFailing(false)}>All</button>
              <button type="button" className={failing ? "active" : ""} onClick={() => setFailing(true)}>Err</button>
            </div>
          </div>
          <div className="proj-scroll">
            {listed.map(([name, list]) => (
              <button key={name} type="button" title={failed(list) ? `${name}: some chats have errors` : name} className={`proj-row ${page === "pool" && project === name ? "active" : ""}`} onClick={() => setProject(name)}>
                <span className="p-l"><span className={`p-dot ${failed(list) ? "fail" : ""}`} /><span className="p-name">{name}</span></span>
                <span className="p-r">{count(list.length)}</span>
              </button>
            ))}
            {!matching.length && <div className="px-2 py-2 text-[11.5px]" style={{ color: "var(--ink-mut)" }}>No matching projects</div>}
          </div>
          {!term && !failing && projects.length > SHOWN && (
            <button className="proj-more" type="button" onClick={() => setAll(!all)}>
              <span>{all ? "Show fewer" : `Show all ${projects.length}`}</span><span>{all ? "↑" : "↓"}</span>
            </button>
          )}
        </div>
      )}

      <button id="rail-footer" className="side-foot" type="button" onClick={() => go("overview")} title="Open overview">
        <span className="sf-row">
          <span className="sf-t"><span className={`sf-dot ${active.length ? "live" : ""}`} style={active.length ? undefined : { background: now.tone }} /><span className="sf-names">{names || gpuCard.short}</span></span>
          <span>{cards.length ? `${Math.round(temp)}°C · ${Math.round(watts)}W` : "—"}</span>
        </span>
        {!status?.external && (
          <>
            <span className="sf-bar">
              <span className="sf-fill" style={{ width: share(writing), background: "var(--accent)" }} />
              <span className="sf-fill" style={{ width: share(reading), background: "var(--warn)" }} />
              <span className="sf-fill" style={{ width: share(Math.max(0, used - running * scale)), background: "var(--line-strong)" }} />
            </span>
            <span className="sf-row">
              <span>Context {status?.engine ? `${Math.round((100 * used) / total)}%` : "—"}</span>
              <span>{status?.engine ? `${k(used)} / ${k(total)}` : "—"}</span>
            </span>
          </>
        )}
      </button>
    </aside>
  )
}
