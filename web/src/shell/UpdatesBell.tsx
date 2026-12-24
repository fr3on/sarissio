import { Bell } from "lucide-react"
import { useEffect, useState } from "react"
import { remote } from "@/lib/studio"

type Found = { behind: number; latest?: string; error?: string }

const SEEN = "updates-found"
const EVERY = 6 * 60 * 60 * 1000

/** One line for each thing that has something newer. A check that fails says nothing. */
async function look() {
  const [app, engine] = await Promise.all([remote<Found>("update", { do: "check" }), remote<Found>("update", { do: "engine-check" })])
  const line = (name: string, r: Found) => r.error || !r.behind ? [] : [`${name} ${r.latest ?? "has new changes"}${r.latest ? " is available" : ""}`]
  return [...line("Sarissio", app), ...line("Radiance", engine)]
}

/** A bell that is marked when there is something to install. */
export function UpdatesBell() {
  const [open, setOpen] = useState(false)
  const [found, setFound] = useState<string[]>([])

  useEffect(() => {
    const load = async () => {
      // Kept for this tab, so that reloading does not ask GitHub and Codeberg again.
      const kept = JSON.parse(sessionStorage.getItem(SEEN) ?? "null") as { at: number; lines: string[] } | null
      if (kept && Date.now() - kept.at < EVERY) return setFound(kept.lines)
      const lines = await look()
      sessionStorage.setItem(SEEN, JSON.stringify({ at: Date.now(), lines }))
      setFound(lines)
    }
    void load()
    const timer = setInterval(load, EVERY)
    return () => clearInterval(timer)
  }, [])

  useEffect(() => {
    if (!open) return
    const close = () => setOpen(false)
    const escape = (e: KeyboardEvent) => e.key === "Escape" && close()
    addEventListener("click", close)
    addEventListener("keydown", escape)
    return () => (removeEventListener("click", close), removeEventListener("keydown", escape))
  }, [open])

  return (
    <div className="relative">
      <button className="btn w-[32px] p-0 relative" aria-label={found.length ? `Notifications: ${found.length}` : "Notifications"} aria-haspopup="menu" aria-expanded={open} onClick={(e) => (e.stopPropagation(), setOpen(!open))}>
        <Bell size={14} />
        {found.length > 0 && <span className="absolute top-[5px] right-[6px] w-[7px] h-[7px] rounded-full" style={{ background: "var(--accent)" }} />}
      </button>
      {open && (
        <div role="menu" className="absolute right-0 top-[38px] w-[250px] rounded-[8px] b-all py-1 z-50" style={{ background: "var(--bg-canvas)", boxShadow: "0 12px 32px rgba(0,0,0,0.16)" }}>
          {found.length === 0 ? <div className="px-3 py-2 text-[12px]" style={{ color: "var(--ink-mut)" }}>Nothing new.</div>
            : found.map((line) => <a key={line} role="menuitem" className="block px-3 py-2 text-[12px] row-hover" href="/settings/versions">{line}</a>)}
        </div>
      )}
    </div>
  )
}
