import { useCallback, useEffect, useState } from "react"
import { Table, num, td } from "@/components/bits"
import { HistoryTools } from "@/components/HistoryTools"
import { SyncAgent } from "@/components/SyncAgent"
import { call } from "@/lib/api"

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
  const rows = data.projects.filter((p) => tool === "all" || p.tool === tool)
  const open = rows.filter((p) => !p.enabled) // what can still be picked
  const chosen = open.filter((p) => picked.has(id(p)))
  const every = open.length > 0 && chosen.length === open.length
  const selectAll = (
    <input type="checkbox" aria-label="Select all" title="Select all" disabled={!open.length} checked={every || (rows.length > 0 && !open.length)}
      ref={(box) => { if (box) box.indeterminate = chosen.length > 0 && !every }}
      onChange={() => setPicked(new Set(every ? [] : open.map(id)))} />
  )
  const on = SOURCES.filter(([key]) => key && !data.paused.includes(key)).length
  const connected = data.computers.filter((c) => c.ago < 90)

  return (
    <div className="flex flex-col gap-5">
      <Box title="Continuous data sync" help="Chats from your computers, with keys removed by pattern (it can miss some). What agents find in them is sent to the model."
        footer={<><span style={{ color: "var(--ink-mut)" }}>{on} of {SOURCES.length} sources on</span><button className="btn btn-sm btn-accent" disabled={!connected.length} onClick={() => options({ now: true }, "Asked: it starts within 15 seconds.")}>Sync now</button></>}>
        <div className="px-5 py-3.5">
          {data.computers.map((c) => (
            <div key={c.name} className="flex items-center justify-between gap-3 py-0.5">
              <span className="text-[13px] font-medium">{c.name}</span>
              <span className="inline-flex items-center gap-1.5 mono text-[11px]" style={{ color: c.error ? "var(--err)" : c.ago < 90 ? "var(--ok)" : "var(--ink-mut)" }}>
                <span className="dot" style={{ width: 6, height: 6, background: "currentColor" }} />{c.error || (c.ago < 90 ? "connected" : `offline · last seen ${since(c.ago)}`)}
              </span>
            </div>
          ))}
          {!data.computers.length && <div className="text-[12.5px] mb-3">No computer has connected yet. Get the sync program and run it on the computer with your chats.</div>}
          <details open={!connected.length} className="mt-1">
            <summary className="text-[12.5px] font-medium cursor-pointer mb-3">Sync program: download and steps</summary>
            <SyncAgent />
          </details>
        </div>
        <div className="px-5 py-3.5 flex items-center justify-between gap-4 flex-wrap">
          <div><div className="text-[13px] font-medium">Background sync</div><div className="text-[12px]" style={{ color: "var(--ink-mut)" }}>While the program above is running.</div></div>
          <select value={data.interval} onChange={(e) => options({ interval: Number(e.target.value) })} aria-label="Background sync">
            <option value={300}>Every 5 minutes</option><option value={900}>Every 15 minutes</option><option value={3600}>Every hour</option><option value={0}>Manual only</option>
          </select>
        </div>
        <div className="px-5 py-3.5 flex items-center justify-between gap-4 flex-wrap">
          <div><div className="text-[13px] font-medium">Conflict handling</div><div className="text-[12px]" style={{ color: "var(--ink-mut)" }}>A chat that is already here and has grown since.</div></div>
          <div className="seg">
            <button className={data.conflict === "skip" ? "active" : ""} onClick={() => options({ conflict: "skip" })}>Skip existing</button>
            <button className={data.conflict === "update" ? "active" : ""} onClick={() => options({ conflict: "update" })}>Update</button>
          </div>
        </div>
        {SOURCES.map(([key, name, path]) => (
          <div key={name} className="px-5 py-3.5 flex items-center justify-between gap-4 flex-wrap">
            <div className="flex items-center gap-3.5">
              <label className="switch">
                <input type="checkbox" aria-label={name} disabled={!key} checked={!!key && !data.paused.includes(key)} onChange={(e) => options({ tool: key, paused: !e.target.checked })} />
                <span className="switch-track" style={key ? undefined : { opacity: 0.45 }}><span className="switch-knob" /></span>
              </label>
              <div><div className="font-medium text-[13px]">{name}</div><div className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{path}</div></div>
            </div>
            <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>
              {key ? `${data.projects.filter((p) => p.tool === key).reduce((n, p) => n + p.synced, 0)} chats here` : "not supported yet"}
            </span>
          </div>
        ))}
      </Box>

      <Box title="History for your agents" help="An address agents connect to instead of SSH. It can read chats, never change them.">
        <div className="px-5 py-3.5"><HistoryTools /></div>
      </Box>

      <section>
        <div className="flex items-end justify-between b-b pb-3 mb-4 gap-4 flex-wrap">
          <div>
            <h2 className="text-[17px] font-semibold tracking-[-0.02em] m-0">Import chats</h2>
            <p className="text-[12.5px] mt-0.5 mb-0" style={{ color: "var(--ink-sec)" }}>Project by project. An imported project stays in sync.</p>
          </div>
          <select value={tool} onChange={(e) => setTool(e.target.value)} aria-label="Tool">
            <option value="all">All tools</option><option value="claude">Claude Code</option><option value="opencode">opencode</option>
          </select>
        </div>
        <div className="b-all rounded-[8px] overflow-auto max-h-[420px]" style={{ background: "var(--bg-canvas)" }}>
          <Table head={[[selectAll], ["Tool"], ["Project folder"], ["Chats", true], ["Here", true], ["Size", true], ["State", true]]}>
            {rows.map((p) => (
              <tr key={id(p)} className="row-hover">
                <td className={td}>
                  <input type="checkbox" aria-label={`Select ${short(p.project)}`} disabled={p.enabled} checked={p.enabled || picked.has(id(p))}
                    onChange={() => { const next = new Set(picked); if (!next.delete(id(p))) next.add(id(p)); setPicked(next) }} />
                </td>
                <td className={`${td} whitespace-nowrap`}>{NAME[p.tool]}</td>
                <td className={td}><span className="mono text-[11.5px] block truncate max-w-[220px]" title={`${p.computer}: ${p.project}`}>{short(p.project)}</span></td>
                <td className={num}>{p.chats}</td>
                <td className={num}>{p.synced}</td>
                <td className={`${num} whitespace-nowrap`}>{size(p.bytes)}</td>
                <td className={`${td} text-right text-[11.5px] whitespace-nowrap`}>
                  {p.enabled ? <button className="btn btn-sm" onClick={() => set(p, false)}>{p.synced ? "Remove" : "Waiting · cancel"}</button> : <span style={{ color: "var(--ink-mut)" }}>Ready</span>}
                </td>
              </tr>
            ))}
          </Table>
          {!rows.length && <div className="p-5 text-center text-[12px]" style={{ color: "var(--ink-mut)" }}>Projects appear once a computer connects.</div>}
        </div>
        <div className="mt-4 flex items-center justify-between gap-3 flex-wrap">
          <span className="flex items-center gap-3 mono text-[11.5px]" style={{ color: "var(--ink-sec)" }}>
            {chosen.length} project(s) · {chosen.reduce((n, p) => n + p.chats, 0)} chat(s) selected
          </span>
          <button className="btn btn-primary" disabled={!chosen.length} onClick={async () => { for (const p of chosen) await set(p, true); setPicked(new Set()) }}>Import selected</button>
        </div>
      </section>
      {note && <div role="status" className="text-[12px]" style={{ color: "var(--ink-mut)" }}>{note}</div>}
    </div>
  )
}
