import { ArrowUp, Bell, RefreshCw } from "lucide-react"
import { useCallback, useEffect, useState } from "react"
import { remote } from "@/lib/studio"
import { progress, type State } from "@/lib/update"

type Found = { behind: number; latest?: string; error?: string }
type Item = { name: "Sarissio" | "Radiance"; latest: string | null }
type Kept = { at: number; items: Item[] }

const SEEN = "updates-available"
const EVERY = 6 * 60 * 60 * 1000
const muted = { color: "var(--ink-mut)" }

/** What has something newer. A check that fails says nothing. */
async function look(): Promise<Kept> {
  const [app, engine] = await Promise.all([remote<Found>("update", { do: "check" }), remote<Found>("update", { do: "engine-check" })])
  const item = (name: Item["name"], r: Found): Item[] => r.error || !r.behind ? [] : [{ name, latest: r.latest ?? null }]
  return { at: Date.now(), items: [...item("Sarissio", app), ...item("Radiance", engine)] }
}

const ago = (at: number) => {
  const mins = Math.round((Date.now() - at) / 60_000)
  return mins < 1 ? "just now" : mins < 60 ? `${mins} min ago` : `${Math.round(mins / 60)} h ago`
}

function Line({ icon, title, sub, children }: { icon: React.ReactNode; title: string; sub: string; children?: React.ReactNode }) {
  return (
    <div className="flex items-center gap-3 px-3.5 py-3">
      <span className="w-[30px] h-[30px] shrink-0 rounded-lg grid place-items-center" style={{ background: "var(--bg-hover)", color: "var(--accent)" }}>{icon}</span>
      <span className="flex-1 min-w-0">
        <span className="block text-[12.5px] font-semibold">{title}</span>
        <span className="block text-[11.5px]" style={muted}>{sub}</span>
      </span>
      {children}
    </div>
  )
}

/** A bell that is marked when there is something to install, or something installing. */
export function UpdatesBell() {
  const [open, setOpen] = useState(false)
  const [kept, setKept] = useState<Kept | null>(() => JSON.parse(sessionStorage.getItem(SEEN) ?? "null") as Kept | null)
  const [checking, setChecking] = useState(false)
  const [state, setState] = useState<State | null>(null)

  // Kept for this tab, so that reloading does not ask GitHub and Codeberg again.
  const check = useCallback(async () => {
    setChecking(true)
    const found = await look()
    sessionStorage.setItem(SEEN, JSON.stringify(found))
    setKept(found)
    setChecking(false)
  }, [])

  useEffect(() => {
    const due = () => {
      const last = JSON.parse(sessionStorage.getItem(SEEN) ?? "null") as Kept | null
      if (!last || Date.now() - last.at >= EVERY) void check()
    }
    due()
    const timer = setInterval(due, 60_000)
    return () => clearInterval(timer)
  }, [check])

  const running = !!state?.running
  useEffect(() => {
    const load = async () => {
      const r = await remote<State>("update", { do: "state" })
      if (!r.error) setState(r)
    }
    void load()
    const timer = setInterval(load, running ? 4000 : 30_000)
    return () => clearInterval(timer)
  }, [running, open])

  useEffect(() => {
    if (!open) return
    const close = () => setOpen(false)
    const escape = (e: KeyboardEvent) => e.key === "Escape" && close()
    addEventListener("click", close)
    addEventListener("keydown", escape)
    return () => (removeEventListener("click", close), removeEventListener("keydown", escape))
  }, [open])

  const have = (name: Item["name"]) => (name === "Radiance" ? state?.engine : state?.version) || null
  // What is already installed is no longer news, however long ago it was looked up.
  const items = (kept?.items ?? []).filter((i) => !i.latest || i.latest !== have(i.name))
  const engine = running && state!.log.some((l) => l.includes("the engine keeps running"))
  const build = engine ? progress(state!) : null
  const count = running ? 1 : items.length

  return (
    <div className="relative">
      <button className="btn w-[32px] p-0 relative" aria-label={count ? `Notifications: ${count}` : "Notifications"} aria-haspopup="dialog" aria-expanded={open} onClick={(e) => (e.stopPropagation(), setOpen(!open))}>
        <Bell size={14} />
        {count > 0 && <span className="absolute top-[5px] right-[6px] w-[7px] h-[7px] rounded-full" style={{ background: "var(--accent)" }} />}
      </button>
      {open && (
        <div role="dialog" aria-label="Updates" onClick={(e) => e.stopPropagation()} className="absolute right-0 top-[38px] w-[300px] rounded-xl b-all z-50 overflow-hidden" style={{ background: "var(--bg-canvas)", boxShadow: "0 12px 32px rgba(0,0,0,0.16)" }}>
          <div className="flex justify-between items-center px-3.5 py-2.5 b-b">
            <span className="text-[12.5px] font-semibold">Updates</span>
            <span className="text-[11.5px]" style={muted}>{running ? "installing" : items.length ? `${items.length} available` : ""}</span>
          </div>
          {running ? (
            <a href="/settings/versions" className="block row-hover">
              <Line icon={<RefreshCw size={14} className="animate-spin" />} title={engine ? "Radiance" : "Sarissio"} sub={build ? `Building · ${build.left || `step ${build.done} of ${build.total}`}` : "Installing"} />
              {build && <div className="h-[3px] mx-3.5 mb-3 rounded-full overflow-hidden" style={{ background: "var(--bg-hover)" }}><div className="h-full" style={{ width: `${(build.done / build.total) * 100}%`, background: "var(--accent)" }} /></div>}
            </a>
          ) : items.length ? items.map((i) => (
            <Line key={i.name} icon={<ArrowUp size={14} />} title={`${i.name}${i.latest ? ` ${i.latest}` : ""}`} sub={`${i.name === "Radiance" ? "Engine" : "App"}${have(i.name) ? ` · you have ${have(i.name)}` : ""}`}>
              <a className="btn btn-sm btn-primary" href="/settings/versions">View</a>
            </Line>
          )) : <div className="px-3.5 py-4 text-[12px] text-center" style={muted}>{checking ? "Checking…" : "Everything is up to date."}</div>}
          <div className="px-3.5 py-2 b-t text-center text-[11.5px]" style={muted}>
            {running ? (engine ? "The current engine keeps answering" : "The app restarts on the way")
              : <>{kept ? `Checked ${ago(kept.at)} · ` : ""}<button className="underline cursor-pointer" disabled={checking} onClick={check}>{checking ? "Checking…" : "Check now"}</button></>}
          </div>
        </div>
      )}
    </div>
  )
}
