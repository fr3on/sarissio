import "./project.css"
import { useCallback, useEffect, useState, type ReactNode } from "react"
import { call } from "@/lib/api"
import { GENERAL, nameOf, projectOf, type Chat } from "@/lib/chats"
import { count } from "@/lib/format"
import { to } from "@/lib/router"
import type { Ui } from "@/App"
import { Knowledge, type Before, type Fact } from "@/views/Knowledge"
import { Pager } from "@/views/Pager"
import { SentPreview } from "@/views/SentPreview"

type Data = { facts: Fact[]; share: boolean; sent: string }
type Job = { running: boolean; done: number; total: number; added: number; error: string; project?: string; chat?: string; chatAt?: number; chats?: number; seconds?: number }

const SIZE = 12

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

const span = (seconds: number) => (seconds < 60 ? `${seconds}s` : `${Math.floor(seconds / 60)}m ${seconds % 60}s`)

/** How far the model is through the new chats. */
function Reading({ job, here }: { job: Job; here: boolean }) {
  const share = job.total ? job.done / job.total : 0
  // A guess from the pieces so far, once there is one to go by.
  const left = job.done && job.seconds ? Math.round((job.seconds / job.done) * (job.total - job.done)) : 0
  return (
    <div className="reading" role="status">
      <div className="reading-top">
        <strong>{here ? "Reading new chats" : `Reading the chats of ${job.project}`}</strong>
        <span className="mono">{job.total ? `${Math.round(100 * share)}%` : "starting"}</span>
      </div>
      <div className="reading-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(100 * share)}><i style={{ width: `${Math.max(2, 100 * share)}%` }} /></div>
      {!!job.total && <div className="reading-chat">Chat {job.chatAt} of {job.chats}: <span dir="auto">{job.chat || "untitled"}</span></div>}
      <div className="note">
        {[job.total ? `part ${Math.min(job.done + 1, job.total)} of ${job.total}` : "", `${job.added} ${job.added === 1 ? "fact" : "facts"} found`, `${span(job.seconds ?? 0)} so far`, left ? `about ${span(left)} left` : ""].filter(Boolean).join(" · ")}
      </div>
    </div>
  )
}

/** One project: what agents know about it, what waits for a yes, and its chats. */
export function Project({ name, chats, ui }: { name: string; chats: Chat[]; ui: Ui }) {
  const [data, setData] = useState<Data | null>(null)
  const [error, setError] = useState("")
  const [job, setJob] = useState<Job | null>(null)
  const [preview, setPreview] = useState(false)
  const [page, setPage] = useState(0)

  const load = useCallback(async () => {
    const r = await call<Data>("project", { project: name })
    setError(r.error ?? "")
    if (!r.error) setData(r)
  }, [name])
  useEffect(() => void load(), [load])
  // A reading started earlier, or from another browser, is picked up again.
  useEffect(() => void call<Job>("progress").then((r) => r.running && r.project && setJob(r)), [name])

  // Facts show up as they are found, not only at the end.
  useEffect(() => void (job?.running && job.project === name && load()), [job?.added])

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
    const r = await call<{ before?: Before[] }>("fact", { project: name, ...body })
    if (r.error) ui.toast(r.error)
    await load()
    return r.error ? null : (r.before ?? [])
  }
  const study = async () => {
    const r = await call<Job>("study", { project: name })
    if (r.error) ui.toast(r.error)
    else setJob(r)
  }

  const mine = chats.filter((c) => projectOf(c) === name)
  const facts = data?.facts ?? []
  const kept = facts.filter((f) => f.state === "kept")
  const always = kept.filter((f) => f.tier === "core").length
  const at = Math.min(page, Math.max(0, Math.ceil(mine.length / SIZE) - 1))
  const failed = mine.reduce((n, c) => n + c.errors, 0)
  const tools = [...Map.groupBy(mine, (c) => c.source)]
  const general = name === GENERAL
  const folder = general ? "" : (mine[0]?.project ?? "")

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
          <a className="btn" href={to("project", name, "chat")}>Browse chats</a>
          <button className="btn btn-primary" onClick={study} disabled={job?.running}>{job?.running ? "Reading…" : "Read new chats"}</button>
          <button className="btn" onClick={() => setPreview(true)}>Preview what agents get</button>
        </div>
      </div>

      {error && <p className="note bad">{error}</p>}

      {job?.running && <Reading job={job} here={job.project === name} />}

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

      {data && <Knowledge key={name} facts={facts} sent={data.sent} share={data.share} general={general} ui={ui} change={change} />}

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

      {preview && <SentPreview project={general ? "general" : name} facts={facts} sent={data?.sent ?? ""} share={!!data?.share} ui={ui} close={() => setPreview(false)} />}
    </div>
  )
}
