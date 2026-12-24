import { useState } from "react"
import { call } from "@/lib/api"

export type Job = { id: number; args: { settings: Record<string, unknown>; rehearse?: boolean }; state: "queued" | "running" | "done" | "restored" | "failed" | "busy"; message: string; seconds: number }

const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`
const WORDS: Record<string, string> = { seqs: "agents", context: "context", model: "model", headroom: "memory free", threshold: "cleanup", listen: "address", timeout: "timeout", keepalive: "heartbeat", auth: "API key" }

/** The settings changes in the queue, in a corner: the app stays usable while they run. */
export function Jobs({ jobs, engine, loaded, retry }: { jobs: Job[]; engine?: string; loaded: boolean; retry: (job: Job) => void }) {
  const [closed, setClosed] = useState<Set<number>>(new Set())
  // A success leaves by itself; a problem stays until it is closed.
  const shown = jobs.filter((j) => !closed.has(j.id) && !(j.state === "done" && j.seconds > 20))
  if (!shown.length) return null
  // Hidden at once here, and forgotten by the server so a reload does not bring it back.
  const close = (id: number) => {
    setClosed((old) => new Set(old).add(id))
    void call("jobs-close", { id })
  }
  const step = engine === "activating" || engine === "deactivating" ? "Restarting the engine." : engine === "active" && !loaded ? "Loading the model into GPU memory." : "Applying and checking that the model answers."
  return (
    <div className="fixed right-4 top-[68px] z-[60] w-[min(360px,calc(100vw-2rem))] flex flex-col gap-2" aria-live="polite">
      {shown.map((j) => {
        const bad = j.state === "failed" || j.state === "restored"
        const what = j.args.rehearse ? "rollback test" : Object.entries(j.args.settings).map(([key, v]) => `${WORDS[key] ?? key} ${v}`).join(", ")
        return (
          <div key={j.id} className="p-3.5 rounded-[10px] b-all shadow-lg" style={{ background: "var(--bg-canvas)" }}>
            <div className="flex items-center justify-between gap-2">
              <span className="text-[12.5px] font-semibold" style={{ color: bad ? "var(--err)" : j.state === "done" ? "var(--ok)" : "var(--ink)" }}>
                {{ queued: "Waiting its turn", running: "Applying settings", done: "Applied", restored: "Put back", failed: "Not applied", busy: "Waiting for you" }[j.state]}
              </span>
              <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{j.state === "running" || j.state === "queued" ? clock(j.seconds) : ""}</span>
            </div>
            <div className="mono text-[11px] truncate mt-0.5" style={{ color: "var(--ink-mut)" }} title={what}>{what}</div>
            <div className="text-[11.5px] mt-1.5" style={{ color: "var(--ink-sec)" }}>{j.state === "running" ? step : j.state === "queued" ? "Starts when the one before it ends." : j.message}</div>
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
