import { useCard } from "@/lib/card"
import { Search as SearchIcon } from "lucide-react"
import { useState } from "react"
import { projectOf, GENERAL, type Chat } from "@/lib/chats"
import { k, count } from "@/lib/format"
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

/** The menu on the left: pages, projects and the card. */
export function Rail({ page, project, chats, status, now, search, go, setProject }: Props) {
  const gpuCard = useCard()
  const [filter, setFilter] = useState("")
  // The projects worked in last come first.
  const groups = new Map<string, Chat[]>()
  for (const chat of chats) {
    const group = groups.get(projectOf(chat))
    if (group) group.push(chat)
    else groups.set(projectOf(chat), [chat])
  }
  const latest = (list: Chat[]) => list.reduce((date, c) => (c.date > date ? c.date : date), "")
  const projects = [...groups].sort((a, b) => Number(a[0] === GENERAL) - Number(b[0] === GENERAL) || latest(b[1]).localeCompare(latest(a[1])) || a[0].localeCompare(b[0]))
  const shown = projects.filter(([name]) => name.toLowerCase().includes(filter.trim().toLowerCase()))
  const badge = (id: Page) => (id === "requests" && status?.gateway?.active.length ? <span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{status.gateway.active.length}</span> : null)
  const gpu = status?.gpu
  const used = status?.engine?.kv_tokens_total ? (100 * status.engine.kv_tokens_used) / status.engine.kv_tokens_total : 0

  return (
        <aside id="left-rail" className="b-r p-3 flex flex-col justify-between min-h-0" style={{ background: "var(--bg-shell)" }}>
          <div className="flex flex-col gap-3 min-h-0 flex-1">
            <button onClick={search} className="w-full h-[32px] px-2.5 rounded-[6px] b-all flex items-center justify-between text-[12px] shrink-0 max-[980px]:hidden" style={{ background: "var(--bg-canvas)", color: "var(--ink-mut)" }}>
              <span className="inline-flex items-center gap-2"><SearchIcon size={13} />Search...</span><span className="kbd">⌘K</span>
            </button>
            <nav id="rail-groups" className="flex flex-col gap-0.5 shrink-0" aria-label="Navigation">
              {MENU.map(([id, label, Icon]) => (
                <a key={id} href={to(id)} className={`nav-btn ${page === id || (page === "map" && id === "pool") ? "active" : ""}`} aria-current={page === id ? "page" : undefined}>
                  <span className="flex items-center gap-2.5"><Icon size={15} strokeWidth={1.6} /><span>{label}</span></span>{badge(id)}
                </a>
              ))}
            </nav>
            {!!projects.length && (
              <div id="rail-projects" className="b-t pt-3 mt-1 flex flex-col gap-2 min-h-0 flex-1">
                <div className="rail-group-label px-2.5 flex items-center justify-between text-[10.5px] font-medium uppercase tracking-[0.06em]" style={{ color: "var(--ink-mut)" }}>
                  <span>Projects</span><span className="mono">{projects.length}</span>
                </div>
                {projects.length > 8 && <input type="text" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Filter projects" aria-label="Filter projects" className="h-[28px] w-full shrink-0 text-[12px]" />}
                <div className="rail-scroll flex flex-col gap-px min-h-0 overflow-y-auto">
                  {shown.map(([name, list]) => {
                    const failed = list.some((c) => c.errors)
                    return (
                      <button key={name} title={failed ? `${name}: some chats have errors` : name} className={`nav-btn shrink-0 ${page === "pool" && project === name ? "active" : ""}`} onClick={() => setProject(name)}>
                        <span className="mono text-[11.5px] min-w-0 truncate">{name}</span>
                        <span className="inline-flex items-center gap-1.5 shrink-0 mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>
                          {failed && <span className="dot" style={{ width: 4, height: 4, background: "var(--err)" }} />}{count(list.length)}
                        </span>
                      </button>
                    )
                  })}
                  {!shown.length && <div className="px-2.5 py-2 text-[11.5px]" style={{ color: "var(--ink-mut)" }}>No project matches.</div>}
                </div>
              </div>
            )}
          </div>
          <div id="rail-footer" className="b-t pt-3 mt-3 px-1.5 flex flex-col gap-2">
            <button className="w-full flex items-center justify-between gap-2 bg-transparent border-0 p-0 cursor-pointer text-left hover:opacity-75" onClick={() => go("overview")} title="Open overview">
              <span className="inline-flex items-center gap-1.5 text-[11.5px] font-medium" style={{ color: "var(--ink)" }}>
                <span className="dot" style={{ width: 6, height: 6, background: now.tone }} />1× {gpuCard.short}
              </span>
              <span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{gpu ? `${gpu.temp}°C · ${gpu.watts}W` : "—"}</span>
            </button>
            {!status?.external && <button className="w-full bg-transparent border-0 p-0 cursor-pointer text-left hover:opacity-80 flex flex-col gap-1.5" onClick={() => go("requests")} title="Open requests">
              <span className="block h-[3px] w-full rounded-full overflow-hidden" style={{ background: "var(--bg-hover)" }}>
                <span className="block h-full" style={{ width: `${used}%`, background: "var(--ink-sec)" }} />
              </span>
              <span className="flex items-center justify-between mono text-[10px]" style={{ color: "var(--ink-mut)" }}>
                <span>Context {status?.engine ? `${Math.round(used)}%` : "—"}</span>
                <span>{status?.engine ? `${k(status.engine.kv_tokens_used)} / ${k(status.engine.kv_tokens_total)}` : "—"}</span>
              </span>
            </button>}
          </div>
        </aside>
  )
}
