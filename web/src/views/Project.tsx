import "./project.css"
import { useCallback, useEffect, useState, type ReactNode } from "react"
import { call } from "@/lib/api"
import { GENERAL, nameOf, projectOf, type Chat } from "@/lib/chats"
import { count } from "@/lib/format"
import { to } from "@/lib/router"
import type { Ui } from "@/App"
import { Pager } from "@/views/Pager"

type Fact = {
  id: number
  group: string
  text: string
  state: "pending" | "kept"
  pinned: boolean
  tier: "core" | "mcp"
  replaces: string
  chat: string
  chat_title: string
  date: string
}
type Data = { facts: Fact[]; share: boolean; sent: string }
type Job = { running: boolean; done: number; total: number; added: number; error: string }

const GROUPS: [string, string][] = [["what", "What it is"], ["decisions", "Decisions"], ["gotchas", "Gotchas"], ["where", "Where things are"], ["run", "How to run"], ["open", "Still open"]]
const SHOWN = 4
const SIZE = 12

/** Text with `code` between backticks. */
const rich = (text: string): ReactNode => text.split(/`([^`]+)`/g).map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part))
const short = (date: string) => date.slice(0, 10)

/** How busy a chat was from start to end, its failures in red. */
function Spark({ chat }: { chat: Chat }) {
  const size = Math.max(1, Math.ceil(chat.dna.length / 12))
  const parts = Array.from({ length: Math.ceil(chat.dna.length / size) }, (_, i) => chat.dna.slice(i * size, (i + 1) * size))
  const weights = parts.map((p) => p.reduce((n, m) => n + m[1], 0))
  const most = Math.max(1, ...weights)
  return (
    <span className="spark" aria-hidden>
      {parts.map((p, i) => <i key={i} className={p.some((m) => m[0] === "e") ? "bad" : ""} style={{ height: Math.max(2, (weights[i] / most) * 20) }} />)}
    </span>
  )
}

/** One project: what agents know about it, what waits for a yes, and its chats. */
export function Project({ name, chats, ui }: { name: string; chats: Chat[]; ui: Ui }) {
  const [data, setData] = useState<Data | null>(null)
  const [error, setError] = useState("")
  const [job, setJob] = useState<Job | null>(null)
  const [preview, setPreview] = useState(false)
  const [editing, setEditing] = useState<number | null>(null)
  const [open, setOpen] = useState<string[]>([])
  const [page, setPage] = useState(0)

  const load = useCallback(async () => {
    const r = await call<Data>("project", { project: name })
    setError(r.error ?? "")
    if (!r.error) setData(r)
  }, [name])
  useEffect(() => void load(), [load])

  useEffect(() => {
    if (!job?.running) return
    const timer = setTimeout(async () => {
      const r = await call<Job>("progress")
      setJob(r)
      if (!r.running) {
        if (r.error) ui.toast(r.error)
        else ui.toast(r.added ? `${r.added} new facts to review` : "Nothing new to learn")
        load()
      }
    }, 2000)
    return () => clearTimeout(timer)
  }, [job, load, ui])

  const change = async (body: object) => {
    const r = await call("fact", { project: name, ...body })
    if (r.error) ui.toast(r.error)
    await load()
  }
  const study = async () => {
    const r = await call<Job>("study", { project: name })
    if (r.error) ui.toast(r.error)
    else setJob(r)
  }

  const mine = chats.filter((c) => projectOf(c) === name)
  const facts = data?.facts ?? []
  const waiting = facts.filter((f) => f.state === "pending")
  const kept = facts.filter((f) => f.state === "kept")
  const always = kept.filter((f) => f.tier === "core").length
  const at = Math.min(page, Math.max(0, Math.ceil(mine.length / SIZE) - 1))
  const failed = mine.reduce((n, c) => n + c.errors, 0)
  const tools = [...Map.groupBy(mine, (c) => c.source)]
  const general = name === GENERAL
  const folder = general ? "" : (mine[0]?.project ?? "")
  const source = (f: Fact) => f.chat && <button className="chat-link" onClick={() => ui.openChat(f.chat)}>{f.chat_title || "Untitled chat"}</button>

  return (
    <div className="project">
      <div className="proj-head">
        <div>
          <h1 className="proj-title">{name}</h1>
          <div className="proj-meta">
            {general ? <span className="note">Quick chats started without a project folder</span> : <button className="path-btn" onClick={() => ui.copy(folder, "Copied folder path")} title="Copy folder path">{folder}</button>}
            {tools.map(([tool, list]) => <span key={tool} className="tool-tag">{tool} · {list.length}</span>)}
          </div>
        </div>
        <div className="head-actions">
          <a className="btn btn-primary" href={to("project", name, "chat")}>Read chats</a>
          <button className="btn" onClick={study} disabled={job?.running}>{job?.running ? `Reading chat ${Math.min(job.done + 1, job.total || 1)} of ${job.total || "…"}` : "Read new chats"}</button>
          <button className="btn" onClick={() => setPreview(true)}>Preview what agents get</button>
        </div>
      </div>

      {error && <p className="note bad">{error}</p>}

      {!general && (
        <div className="share-bar">
          <div>
            <strong>Share knowledge with agents in this project</strong>
            <div className="note">{data?.share ? `On: ${always} kept facts are sent at the start, ${kept.length - always} more when asked.` : "Off: agents get nothing from here."}</div>
          </div>
          <button className="switch-btn" role="switch" aria-checked={!!data?.share} onClick={() => change({ do: "share", on: !data?.share })}>
            <span>{data?.share ? "On" : "Off"}</span><span className="switch-track" />
          </button>
        </div>
      )}

      <div className="kpi-strip">
        <div><div className="kpi-k">Sessions</div><div className="kpi-v">{mine.length}</div></div>
        <div><div className="kpi-k">Records</div><div className="kpi-v">{count(mine.reduce((n, c) => n + c.records, 0))}</div></div>
        <div><div className="kpi-k">Failed tool calls</div><div className={`kpi-v ${failed ? "fail" : ""}`}>{count(failed)}</div></div>
        <div><div className="kpi-k">Last activity</div><div className="kpi-v">{short(mine[0]?.date ?? "") || "—"}</div></div>
      </div>

      {!!waiting.length && (
        <section>
          <div className="sec-head">
            <h2 className="sec-title">New facts to review <span className="pending-badge">{waiting.length} waiting</span></h2>
            <span className="note">Agents only receive facts after you keep them.</span>
          </div>
          <div className="review-wrap">
            <div className="review-head">
              <span>From recent chats in <strong>{name}</strong> · secrets filtered</span>
              {waiting.length > 1 && <button className="btn btn-sm" onClick={async () => { for (const f of waiting) await change({ do: "keep", id: f.id }) }}>Keep all</button>}
            </div>
            {waiting.map((f, i) => (
              <div className="review-row" key={f.id}>
                <div>
                  <div className="rv-group">{GROUPS.find(([g]) => g === f.group)?.[1]} · {f.replaces ? "updates a fact" : "new fact"}</div>
                  <div className="rv-new">{rich(f.text)}</div>
                  {f.replaces && <div className="rv-old">Replaces: <s>{f.replaces}</s></div>}
                  <div className="rv-src">{source(f)} {short(f.date)}</div>
                </div>
                <div className="rv-actions">
                  <button className={`btn btn-sm ${i === 0 ? "btn-primary" : ""}`} onClick={() => change({ do: "keep", id: f.id })}>Keep</button>
                  <button className="btn btn-sm" onClick={() => change({ do: "dismiss", id: f.id })}>Dismiss</button>
                </div>
              </div>
            ))}
          </div>
        </section>
      )}

      <section>
        <div className="sec-head">
          <h2 className="sec-title">What agents know</h2>
          <span className="note">{always} always sent · {kept.length - always} on demand</span>
        </div>
        <div className="know-grid">
          {!kept.length && <p className="note empty">Nothing kept yet. “Read new chats” asks the model on your server what is worth remembering.</p>}
          {GROUPS.map(([group, title]) => {
            const items = kept.filter((f) => f.group === group)
            if (!items.length) return null
            const all = open.includes(group)
            return (
              <div className="know-group" key={group}>
                <div className="kg-label">{title}<span className="kg-count">{items.length}</span></div>
                <div className="kg-list">
                  {(all ? items : items.slice(0, SHOWN)).map((f) =>
                    editing === f.id ? (
                      <input key={f.id} className="fact-input" autoFocus defaultValue={f.text} onBlur={() => setEditing(null)}
                        onKeyDown={async (e) => {
                          if (e.key === "Escape") setEditing(null)
                          if (e.key === "Enter") { await change({ do: "edit", id: f.id, text: e.currentTarget.value }); setEditing(null) }
                        }} />
                    ) : (
                      <div className="fact-item" key={f.id}>
                        <div>
                          <div className="fact-text">{rich(f.text)}</div>
                          <div className="fact-meta">
                            {f.pinned ? <span className="f-tag pin">Pinned</span> : f.tier === "mcp" && <span className="f-tag">On demand</span>}
                            {source(f)}
                          </div>
                        </div>
                        <div className="fact-actions">
                          <button className="fa-btn" onClick={() => change({ do: "pin", id: f.id })}>{f.pinned ? "Unpin" : "Pin"}</button>
                          <button className="fa-btn" onClick={() => change({ do: "tier", id: f.id })}>{f.tier === "mcp" ? "Always send" : "On demand"}</button>
                          <button className="fa-btn" onClick={() => setEditing(f.id)}>Edit</button>
                          <button className="fa-btn" onClick={() => ui.confirm({ title: "Remove this fact?", text: f.text, yes: "Remove", run: () => change({ do: "remove", id: f.id }) })}>Remove</button>
                        </div>
                      </div>
                    ),
                  )}
                  {items.length > SHOWN && <button className="chat-link more" onClick={() => setOpen(all ? open.filter((g) => g !== group) : [...open, group])}>{all ? "Show fewer" : `Show ${items.length - SHOWN} more`}</button>}
                </div>
              </div>
            )
          })}
        </div>
      </section>

      <section>
        <div className="sec-head"><h2 className="sec-title">Recent sessions</h2><span className="note">Click a session to read it</span></div>
        <div className="table-scroll">
          <table>
            <thead><tr><th>Title</th><th>Tool</th><th>Activity</th><th className="right">Records</th><th className="right">Date</th></tr></thead>
            <tbody>
              {mine.slice(at * SIZE, (at + 1) * SIZE).map((c) => (
                <tr key={c.id} onClick={() => ui.openChat(c.id)}>
                  <td><span className="sess-title">{nameOf(c)}{!!c.errors && <span className="sess-fail">{c.errors} failed</span>}</span></td>
                  <td className="mono">{c.source}</td>
                  <td><Spark chat={c} /></td>
                  <td className="right mono">{count(c.records)}</td>
                  <td className="right mono">{short(c.date)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <Pager page={at} size={SIZE} total={mine.length} go={setPage} />
      </section>

      {preview && (
        <div className="backdrop" onClick={() => setPreview(false)}>
          <div className="modal" role="dialog" aria-modal="true" aria-label="What agents receive" onClick={(e) => e.stopPropagation()}>
            <div className="modal-head"><strong>What agents receive</strong><button className="btn btn-sm" onClick={() => setPreview(false)}>Close</button></div>
            <div className="modal-body">
              {!data?.share && <p className="note">Sharing is off, so nothing is sent now.</p>}
              <pre>{data?.sent || "No facts are sent at the start yet."}</pre>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
