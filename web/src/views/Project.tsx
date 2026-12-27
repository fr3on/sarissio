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

type Data = { facts: Fact[]; share: boolean; sent: string; unread?: number }
type Job = { running: boolean; done: number; total: number; added: number; error: string; project?: string; chat?: string; chatAt?: number; chats?: number; seconds?: number; stop?: boolean }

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
function Reading({ job }: { job: Job }) {
  const share = job.total ? job.done / job.total : 0
  // A guess from the pieces so far, once there is one to go by.
  const left = job.done && job.seconds ? Math.round((job.seconds / job.done) * (job.total - job.done)) : 0
  return (
    <div className="ph-run" role="status">
      <div className="ph-run-top">
        <strong><i className="ph-dot" />{job.stop ? "Stopping after this part…" : job.total ? <>Reading <span dir="auto">“{job.chat || "untitled"}”</span></> : "Starting to read…"}</strong>
        <span className="mono">{job.total ? `${Math.round(100 * share)}%` : ""}</span>
      </div>
      <div className="ph-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(100 * share)}><i style={{ width: `${Math.max(2, 100 * share)}%` }} /></div>
      <div className="ph-run-sub">
        <span>{job.total ? `Chat ${job.chatAt} of ${job.chats} · part ${Math.min(job.done + 1, job.total)} of ${job.total} · ` : ""}{job.added} {job.added === 1 ? "fact" : "facts"} found</span>
        <span>{span(job.seconds ?? 0)} so far{left ? ` · about ${span(left)} left` : ""}</span>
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
  const [review, setReview] = useState(0)
  const [page, setPage] = useState(0)

  const load = useCallback(async () => {
    const r = await call<Data>("project", { project: name })
    setError(r.error ?? "")
    if (!r.error) setData(r)
  }, [name])
  useEffect(() => void load(), [load])
  // A reading started earlier, or from another browser, is picked up again, or its result shown.
  useEffect(() => void call<Job>("progress").then((r) => r.project && (r.running || r.project === name) && setJob(r)), [name])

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
  const stop = async () => setJob(await call<Job>("study", { project: name, do: "stop" }))
  // Only the project being read shows it; the server reads one at a time.
  const reading = !!job?.running && job.project === name
  const study = async () => {
    if (job?.running) return ui.toast(job.project ? `Still reading the chats of ${job.project}. Try again when it finishes.` : "Chats are being imported. Try again when that finishes.")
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
      <div className="ph">
        <div className="ph-head">
          <div className="ph-av" aria-hidden="true">{name.charAt(0).toUpperCase()}</div>
          <div className="ph-id">
            <h1 className="proj-title">{name}</h1>
            {general ? <span className="note">Quick chats started without a project folder</span> : <button className="ph-path" onClick={() => ui.copy(folder, "Copied folder path")} title={`Copy folder path: ${folder}`}><span>&lrm;{folder}</span></button>}
          </div>
          <div className="head-actions">
            {reading
              ? <button className="btn ph-stop" onClick={stop} disabled={job?.stop}>{job?.stop ? "Stopping…" : "■ Stop"}</button>
              : <button className="btn btn-primary" onClick={study}>Read new chats{!!data?.unread && <span className="ph-count">{data.unread}</span>}</button>}
            <a className="btn" href={to("project", name, "chat")}>Chats</a>
            <button className="btn" onClick={() => setPreview(true)}>What agents get</button>
          </div>
        </div>

        {reading && <Reading job={job!} />}
        {job && !job.running && job.project === name && !job.error && (
          <div className="ph-done" role="status">
            <span>✓ {job.stop ? "Stopped" : "Finished"}: <strong>{job.added} new {job.added === 1 ? "fact" : "facts"}</strong>, in {span(job.seconds ?? 0)}.</span>
            {!!job.added && <button className="ph-link" onClick={() => setReview(review + 1)}>Review them →</button>}
          </div>
        )}

        <div className="ph-facts">
          <div><small>Chats</small><b>{mine.length}</b><em>{tools.map(([tool, list]) => `${tool} · ${list.length}`).join(", ")}</em></div>
          <div><small>Records</small><b>{count(mine.reduce((n, c) => n + c.records, 0))}</b></div>
          <div><small>Failed tool calls</small><b className={failed ? "fail" : ""}>{count(failed)}</b></div>
          <div><small>Last activity</small><b>{short(mine[0]?.date ?? "") || "—"}</b></div>
        </div>

        {!general && (
          <div className="ph-share">
            <div>
              <strong>Share knowledge with agents</strong>
              <div className="note">{data?.share ? `On: ${always} kept facts are sent at the start, ${kept.length - always} more when asked.` : "Off: agents in this project get nothing from here."}</div>
            </div>
            <button className="switch-btn" role="switch" aria-checked={!!data?.share} onClick={() => change({ do: "share", on: !data?.share })}>
              <span>{data?.share ? "On" : "Off"}</span><span className="switch-track" />
            </button>
          </div>
        )}
      </div>

      {error && <p className="note bad">{error}</p>}

      {data && <Knowledge key={name} facts={facts} sent={data.sent} share={data.share} general={general} ui={ui} change={change} review={review} />}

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

      {preview && <SentPreview project={general ? "general" : name} facts={facts} sent={data?.sent ?? ""} share={!!data?.share} ui={ui} close={() => setPreview(false)} review={() => (setPreview(false), setReview(review + 1))} />}
    </div>
  )
}
