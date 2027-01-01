import { useRef, useState } from "react"
import { call } from "@/lib/api"
import type { Status } from "@/lib/studio"

export type Job = { id: number; args: { settings: Record<string, unknown>; rehearse?: boolean }; state: "queued" | "running" | "done" | "restored" | "failed" | "busy"; message: string; seconds: number }

const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`
const WORDS: Record<string, string> = { seqs: "agents", context: "context", model: "model", headroom: "memory free", threshold: "cleanup", listen: "address", timeout: "timeout", keepalive: "heartbeat", auth: "API key", second: "decision model", spare: "room for chats", room: "chat memory", share: "GPU memory share", tp: "cards" }

// Changes only the gateway reads; anything else restarts the engine.
const GATEWAY = ["threshold", "listen", "timeout", "auth"]
const STEPS = ["Settings saved", "Restarting the engine", "Loading into GPU memory", "Asking the model a test question"]
const bare = (file: string) => file.replace(/\.rad$/, "")

/** How far a running change has come, and what it is changing. */
function Steps({ job, status, at, dropped }: { job: Job; status: Status | null; at: number; dropped: string }) {
  const { model, second } = job.args.settings as { model?: string; second?: string }
  const file = model ?? second
  const bytes = status?.models.find((m) => m.file === file)?.bytes
  const gpu = status?.gpu
  const last = status?.loads?.[`${model ?? status.settings.model}|${second ?? status.settings.second}`]
  return (
    <>
      {file && <div className="mono text-[11.5px] mt-1.5 break-all">{bare(file)}{bytes ? <span style={{ color: "var(--ink-mut)" }}> · {(bytes / 1e9).toFixed(1)} GB</span> : null}</div>}
      <ol className="list-none m-0 mt-2.5 p-0 text-[12px]">
        {STEPS.map((name, i) => (
          <li key={name} className="flex items-center gap-2.5 py-1" style={{ color: i > at ? "var(--ink-mut)" : "var(--ink)", fontWeight: i === at ? 600 : 400 }}>
            <span className={`w-3.5 text-center ${i === at ? "animate-pulse" : ""}`} style={{ color: i < at ? "var(--ok)" : i === at ? "var(--accent)" : "var(--ink-mut)" }}>{i < at ? "✓" : i === at ? "●" : "○"}</span>
            {i === 2 && status?.boot?.compiling ? `Compiling GPU code · ${status.boot.built} done` : name}
            {i === 2 && at === 2 && gpu && <span className="mono text-[11px] ml-auto font-normal">{(gpu.used / 2 ** 30).toFixed(1)} of {(gpu.total / 2 ** 30).toFixed(1)} GB</span>}
          </li>
        ))}
      </ol>
      {dropped && <div className="text-[11.5px] mt-2 px-2.5 py-2 rounded-[6px]" style={{ background: "var(--bg-hover)" }}>{bare(dropped)} is taken out of the mix: it does not fit beside this model.</div>}
      <div className="flex items-center justify-between gap-2 mt-2.5 text-[11px]" style={{ color: "var(--ink-mut)" }}>
        <span>{last !== undefined && `Last time this took ${clock(last)}. `}If it fails, your old settings come back.</span>
        <a href="/logs/engine" className="btn btn-sm shrink-0">View log</a>
      </div>
    </>
  )
}

/** The settings changes in the queue, in a corner: the app stays usable while they run. */
export function Jobs({ jobs, status, retry }: { jobs: Job[]; status: Status | null; retry: (job: Job) => void }) {
  // Changes whose engine has been seen to go down: until then, what answers is the old one.
  const restarted = useRef(new Set<number>())
  // The decision model as it was before anything now running.
  const before = useRef("")
  const engine = status?.services.engine.state
  const loaded = !!status?.engine && !status?.boot
  const second = status?.settings.second ?? ""
  if (!jobs.some((j) => j.state === "running")) before.current = second
  for (const j of jobs) if (j.state === "running" && !loaded) restarted.current.add(j.id)
  const at = (j: Job) => (!restarted.current.has(j.id) || engine !== "active" ? 1 : loaded ? 3 : 2)
  const [closed, setClosed] = useState<Set<number>>(new Set())
  // A success leaves by itself; a problem stays until it is closed.
  const shown = jobs.filter((j) => !closed.has(j.id) && !(j.state === "done" && j.seconds > 20))
  if (!shown.length) return null
  // Hidden at once here, and forgotten by the server so a reload does not bring it back.
  const close = (id: number) => {
    setClosed((old) => new Set(old).add(id))
    void call("jobs-close", { id })
  }
  return (
    <div className="fixed right-4 top-[68px] z-[60] w-[min(360px,calc(100vw-2rem))] flex flex-col gap-2" aria-live="polite">
      {shown.map((j) => {
        const bad = j.state === "failed" || j.state === "restored"
        const restarts = j.args.rehearse || Object.keys(j.args.settings).some((key) => !GATEWAY.includes(key))
        const steps = j.state === "running" && restarts
        const title = "model" in j.args.settings ? "Switching model" : j.args.settings.second ? "Adding to the mix" : "Applying settings"
        const what = j.args.rehearse ? "rollback test" : Object.entries(j.args.settings).map(([key, v]) => `${WORDS[key] ?? key} ${v}`).join(", ")
        return (
          <div key={j.id} className="p-3.5 rounded-[10px] b-all shadow-lg" style={{ background: "var(--bg-canvas)" }}>
            <div className="flex items-center justify-between gap-2">
              <span className="text-[12.5px] font-semibold" style={{ color: bad ? "var(--err)" : j.state === "done" ? "var(--ok)" : "var(--ink)" }}>
                {{ queued: "Waiting its turn", running: title, done: "Applied", restored: "Put back", failed: "Not applied", busy: "Waiting for you" }[j.state]}
              </span>
              <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{j.state === "running" || j.state === "queued" ? clock(j.seconds) : ""}</span>
            </div>
            {steps ? <Steps job={j} status={status} at={at(j)} dropped={"model" in j.args.settings && before.current && !second ? before.current : ""} /> : <>
            <div className="mono text-[11px] truncate mt-0.5" style={{ color: "var(--ink-mut)" }} title={what}>{what}</div>
            <div className="text-[11.5px] mt-1.5" style={{ color: "var(--ink-sec)" }}>{j.state === "running" ? "Applying." : j.state === "queued" ? "Starts when the one before it ends." : j.message}</div>
            </>}
            {j.state === "running" && <div className="h-[3px] rounded-full overflow-hidden mt-2" style={{ background: "var(--bg-hover)" }}><div className="h-full w-1/3 animate-pulse rounded-full" style={{ background: "var(--accent)" }} /></div>}
            {j.state !== "running" && j.state !== "queued" && (
              <div className="flex justify-end gap-2 mt-2">
                {j.state === "busy" && <button className="btn btn-sm btn-primary" onClick={() => (close(j.id), retry(j))}>Apply anyway</button>}
                <button className="btn btn-sm" onClick={() => close(j.id)}>Close</button>
              </div>
            )}
          </div>
        )
      })}
    </div>
  )
}
