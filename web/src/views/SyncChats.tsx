import { useCallback, useEffect, useState } from "react"
import { count } from "@/lib/format"
import { HistoryTools } from "@/components/HistoryTools"
import { SyncAgent } from "@/components/SyncAgent"
import { call } from "@/lib/api"
import { colorOf } from "@/lib/chats"

type Computer = { name: string; ago: number; error: string }
type Project = { computer: string; tool: "claude" | "opencode"; project: string; chats: number; bytes: number; enabled: boolean; synced: number }
type Sync = { computers: Computer[]; projects: Project[]; user: string; interval: number; conflict: "skip" | "update"; paused: string[] }

const size = (n: number) => (n > 1e9 ? `${(n / 1e9).toFixed(1)} GB` : n > 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.ceil(n / 1e3)} KB`)
const short = (name: string) => name.replace(/^-Users-[^-]+-/, "").replace(/^\/(Users|home)\/[^/]+\//, "~/")
const since = (s: number) => (s < 90 ? `${s}s ago` : s < 5400 ? `${Math.round(s / 60)} min ago` : s < 172_800 ? `${Math.round(s / 3600)} h ago` : `${Math.round(s / 86_400)} days ago`)
const SOURCES = [
  ["claude", "Claude Code", "~/.claude/projects"],
  ["opencode", "opencode", "~/.local/share/opencode"],
  ["", "Codex CLI", "~/.codex"],
  ["", "Cursor", "Cursor workspace storage"],
  ["", "Aider", ".aider.chat.history.md"],
  ["", "Continue", "~/.continue"],
] as const
const NAME: Record<string, string> = { claude: "Claude Code", opencode: "opencode" }
const id = (p: Project) => [p.computer, p.tool, p.project].join("\n")

function Box({ title, help, footer, children }: { title: string; help: string; footer?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="rounded-[10px] b-all overflow-hidden" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-5 py-4 b-b" style={{ background: "var(--bg-subtle)" }}>
        <h2 className="text-[14px] font-semibold tracking-[-0.015em] m-0">{title}</h2>
        <p className="text-[12px] mt-0.5 mb-0" style={{ color: "var(--ink-mut)" }}>{help}</p>
      </div>
      <div className="divide-y">{children}</div>
      {footer && <div className="px-5 py-3 b-t flex items-center justify-between gap-3 flex-wrap text-[12px]" style={{ background: "var(--bg-subtle)" }}>{footer}</div>}
    </section>
  )
}

/** What each computer sends here: how often, from which tools, and which projects. */
export function SyncChats({ onChange }: { onChange?: () => void }) {
  const [data, setData] = useState<Sync | null>(null)
  const [note, setNote] = useState("")
  const [tool, setTool] = useState("all")
  const [picked, setPicked] = useState<Set<string>>(new Set())
  const [query, setQuery] = useState("")
  const [sort, setSort] = useState<"bytes" | "chats" | "name">("bytes")

  const load = useCallback(async () => {
    const r = await call<Sync>("sync")
    if (r.error) return setNote(r.error)
    setData(r)
  }, [])
  useEffect(() => {
    load()
    const timer = setInterval(load, 5000)
    return () => clearInterval(timer)
  }, [load])

  async function options(change: object, said = "Saved") {
    const r = await call("sync-options", change)
    setNote(r.error ?? said)
    await load()
  }

  async function set(p: Project, enabled: boolean) {
    if (!enabled && p.synced > 0 && !confirm(`Remove the ${p.synced} chat(s) of ${short(p.project)} from the server?`)) return
    const r = await call("sync-set", { ...p, enabled })
    setNote(r.error ?? (enabled ? "Its chats arrive at the next sync." : "Removed from the server."))
    await load()
    onChange?.()
  }

  if (!data) return <div className="text-[12.5px]" style={{ color: "var(--ink-mut)" }}>{note || "Loading…"}</div>
  const rows = data.projects
    .filter((p) => (tool === "all" || p.tool === tool) && short(p.project).toLowerCase().includes(query.trim().toLowerCase()))
    .sort((a, b) => (sort === "name" ? short(a.project).localeCompare(short(b.project)) : b[sort] - a[sort]))
  const open = rows.filter((p) => !p.enabled) // what can still be picked
  const syncing = rows.filter((p) => p.enabled)
  // A choice hidden by the search is still a choice.
  const chosen = data.projects.filter((p) => !p.enabled && picked.has(id(p)))
  const every = open.length > 0 && open.every((p) => picked.has(id(p)))
  const flip = (names: string[], add: boolean) => {
    const next = new Set(picked)
    for (const name of names) add ? next.add(name) : next.delete(name)
    setPicked(next)
  }
  const label = (p: Project) => (
    <span className="imp-name" title={`${p.computer}: ${p.project}`}>
      <span className="dot" style={{ width: 7, height: 7, background: colorOf(NAME[p.tool]) }} />
      <span dir="auto">{short(p.project)}{data.computers.length > 1 ? ` · ${p.computer}` : ""}</span>
    </span>
  )
  // The server can hold chats that are no longer on the computer.
  const arrived = (p: Project) => (p.synced < p.chats ? `${count(p.synced)} of ${count(p.chats)} chats` : p.synced > p.chats ? `${count(p.synced)} chats · ${count(p.synced - p.chats)} server only` : `all ${count(p.chats)} chats`)
  const on = SOURCES.filter(([key]) => key && !data.paused.includes(key)).length
  const connected = data.computers.filter((c) => c.ago < 90)

  return (
    <div className="flex flex-col gap-5">
      <section className="rounded-[10px] b-all overflow-hidden" style={{ background: "var(--bg-canvas)" }}>
        {!data.computers.length ? (
          <>
            <div className="px-5 py-4 b-b">
              <h2 className="text-[14px] font-semibold tracking-[-0.015em] m-0">Connect your computer</h2>
              <p className="text-[12px] mt-0.5 mb-0" style={{ color: "var(--ink-mut)" }}>Your chats are sent to this server. Keys are removed by pattern (it can miss some). They travel over your network without encryption.</p>
            </div>
            <div className="px-5 py-4 b-b"><SyncAgent /></div>
            <div className="px-5 py-3.5 text-[12px]" style={{ color: "var(--ink-mut)" }} role="status">Waiting for your computer to connect…</div>
          </>
        ) : (
          <div className="divide-y">
            <div className="px-5 py-4">
              <div className="flex items-start justify-between gap-4 flex-wrap">
                <div className="min-w-0">
                  {data.computers.map((c) => (
                    <div key={c.name} className="mb-1">
                      <div className="flex items-center gap-2 text-[14px] font-semibold">
                        <span className="dot" style={{ width: 8, height: 8, background: c.error ? "var(--err)" : c.ago < 90 ? "var(--ok)" : "var(--ink-mut)" }} />
                        {c.name} {c.error ? "has a problem" : c.ago < 90 ? "is connected" : "is offline"}
                      </div>
                      <div className="text-[11.5px]" style={{ color: c.error ? "var(--err)" : "var(--ink-mut)" }}>{c.error || `Last heard from ${since(c.ago)}`}</div>
                    </div>
                  ))}
                </div>
                <button className="btn btn-primary" disabled={!connected.length} onClick={() => options({ now: true }, "Asked: it starts within 15 seconds.")}>Sync now</button>
              </div>
              <div className="flex gap-8 mt-3">
                {([[data.projects.reduce((n, p) => n + p.synced, 0), "chats here"], [data.projects.filter((p) => p.enabled).length, "projects"], [on, on === 1 ? "tool" : "tools"]] as const).map(([value, name]) => (
                  <div key={name}><div className="mono text-[19px] font-semibold leading-tight">{count(value)}</div><div className="text-[11.5px]" style={{ color: "var(--ink-mut)" }}>{name}</div></div>
                ))}
              </div>
            </div>
            <div className="px-5 py-4">
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                {SOURCES.filter(([key]) => key).map(([key, name, path]) => (
                  <label key={key} className="rounded-[10px] b-all px-3.5 py-3 flex items-center justify-between gap-3 cursor-pointer">
                    <span className="min-w-0">
                      <span className="block text-[13px] font-medium">{name}</span>
                      <span className="block mono text-[10.5px] truncate" style={{ color: "var(--ink-mut)" }} title={path}>{data.projects.filter((p) => p.tool === key).reduce((n, p) => n + p.synced, 0)} chats</span>
                    </span>
                    <span className="switch">
                      <input type="checkbox" aria-label={name} checked={!data.paused.includes(key)} onChange={(e) => options({ tool: key, paused: !e.target.checked })} />
                      <span className="switch-track"><span className="switch-knob" /></span>
                    </span>
                  </label>
                ))}
              </div>
              <div className="text-[11.5px] mt-2.5" style={{ color: "var(--ink-mut)" }}>Not supported yet: {SOURCES.filter(([key]) => !key).map(([, name]) => name).join(", ")}</div>
            </div>
            <div className="px-5 py-3.5 flex items-center justify-between gap-4 flex-wrap">
              <div className="text-[13px] font-medium">How often</div>
              <div className="seg">
                {([[0, "Manual"], [300, "5 min"], [900, "15 min"], [3600, "1 h"]] as const).map(([value, name]) => (
                  <button key={value} className={data.interval === value ? "active" : ""} onClick={() => options({ interval: value })}>{name}</button>
                ))}
              </div>
            </div>
            <div className="px-5 py-3.5 flex items-center justify-between gap-4 flex-wrap">
              <div className="text-[13px] font-medium">A chat that has grown since</div>
              <div className="seg">
                <button className={data.conflict === "skip" ? "active" : ""} onClick={() => options({ conflict: "skip" })}>Keep old copy</button>
                <button className={data.conflict === "update" ? "active" : ""} onClick={() => options({ conflict: "update" })}>Update</button>
              </div>
            </div>
            <details className="px-5 py-3.5">
              <summary className="text-[12.5px] cursor-pointer" style={{ color: "var(--ink-mut)" }}>Add another computer, or reinstall</summary>
              <div className="mt-3"><SyncAgent /></div>
            </details>
          </div>
        )}
      </section>

      <Box title="History for your agents" help="An address agents connect to instead of SSH. It can read chats, never change them.">
        <div className="px-5 py-3.5"><HistoryTools /></div>
      </Box>

      <section>
        <div className="b-b pb-3 mb-4">
          <h2 className="text-[17px] font-semibold tracking-[-0.02em] m-0">Import chats</h2>
          <p className="text-[12.5px] mt-0.5 mb-0" style={{ color: "var(--ink-sec)" }}>Project by project. An imported project stays in sync.</p>
        </div>
        <div className="flex items-center gap-2 flex-wrap mb-3">
          <input type="text" dir="auto" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Find a project…" aria-label="Find a project" className="w-[220px]" />
          {([["all", "All tools"], ["claude", "Claude Code"], ["opencode", "opencode"]] as const).map(([key, name]) => (
            <button key={key} type="button" className={`btn btn-sm ${tool === key ? "btn-primary" : ""}`} aria-pressed={tool === key} onClick={() => setTool(key)}>{name}</button>
          ))}
          <span className="flex-1" />
          <select value={sort} onChange={(e) => setSort(e.target.value as typeof sort)} aria-label="Sort by">
            <option value="bytes">Largest first</option><option value="chats">Most chats</option><option value="name">Name</option>
          </select>
        </div>
        <div className="imp">
          <div className="imp-list">
            {open.length > 0 && (
              <>
                <label className="imp-group cursor-pointer">
                  <input type="checkbox" checked={every} onChange={() => flip(open.map(id), !every)} />
                  Ready to import · {open.length}
                </label>
                {open.map((p) => (
                  <label key={id(p)} className="imp-row">
                    <input type="checkbox" checked={picked.has(id(p))} onChange={() => flip([id(p)], !picked.has(id(p)))} />
                    {label(p)}
                    <span className="imp-meta">{count(p.chats)} chat{p.chats === 1 ? "" : "s"} · {size(p.bytes)}</span>
                    <span />
                  </label>
                ))}
              </>
            )}
            {syncing.length > 0 && (
              <>
                <div className="imp-group">Syncing · {syncing.length}</div>
                {syncing.map((p) => (
                  <div key={id(p)} className="imp-row">
                    <span style={{ color: p.synced ? "var(--ok)" : "var(--ink-mut)" }}>{p.synced ? "✓" : "…"}</span>
                    {label(p)}
                    <span>
                      <span className="imp-track"><i style={{ width: `${Math.min(100, (100 * p.synced) / (p.chats || 1))}%` }} /></span>
                      <span className="imp-meta">{p.synced ? arrived(p) : "waiting for the next sync"}</span>
                    </span>
                    <button type="button" className="btn btn-sm justify-self-end" onClick={() => set(p, false)}>{p.synced ? "Remove" : "Cancel"}</button>
                  </div>
                ))}
              </>
            )}
            {!rows.length && <div className="p-5 text-center text-[12px]" style={{ color: "var(--ink-mut)" }}>{data.projects.length ? "No project matches." : "Projects appear once a computer connects."}</div>}
          </div>
          <div className="imp-foot">
            <span className="imp-meta flex-1">{chosen.length} project(s) · {count(chosen.reduce((n, p) => n + p.chats, 0))} chat(s) · {chosen.length ? size(chosen.reduce((n, p) => n + p.bytes, 0)) : "0 KB"} selected</span>
            {chosen.length > 0 && <button type="button" className="btn btn-sm" onClick={() => setPicked(new Set())}>Clear</button>}
            <button className="btn btn-primary" disabled={!chosen.length} onClick={async () => { for (const p of chosen) await set(p, true); setPicked(new Set()) }}>Import selected</button>
          </div>
        </div>
      </section>
      {note && <div role="status" className="text-[12px]" style={{ color: "var(--ink-mut)" }}>{note}</div>}
    </div>
  )
}
