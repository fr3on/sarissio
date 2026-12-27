import { LayoutGrid, Play, RotateCw, Square } from "lucide-react"
import { useEffect, useState } from "react"
import { to } from "@/lib/router"
import { MENU, PAGES, type Page } from "@/shell/pages"
import type { State } from "@/shell/state"

/** The pages that have their own place in the bar; the rest are named there while open. */
const BAR: Page[] = ["overview", "requests", "models"]

type Props = { page: Page; now: State; canStart: boolean; external: boolean; start: () => void; confirm: (verb: "stop" | "restart") => void }

/** On a phone: a floating bar, with every page and the engine controls in a sheet above it. */
export function MobileNav({ page, now, canStart, external, start, confirm }: Props) {
  const [open, setOpen] = useState(false)
  useEffect(() => setOpen(false), [page])
  useEffect(() => {
    if (!open) return
    const escape = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false)
    addEventListener("keydown", escape)
    return () => removeEventListener("keydown", escape)
  }, [open])

  const [, label, Icon] = PAGES.find(([id]) => id === page)!
  const elsewhere = !BAR.includes(page)
  const running = now.key === "running" || now.key === "starting" || now.key === "nogateway"
  const act = (run: () => void) => () => (setOpen(false), run())

  return (
    <div id="mobile-nav">
      {open && (
        <>
          <div className="mob-dim" onClick={() => setOpen(false)} />
          <div id="mob-sheet" className="mob-sheet">
            <div className="mob-grab" />
            <div className="mob-grid">
              {MENU.map(([id, label, Icon]) => (
                <a key={id} href={to(id)} aria-current={page === id ? "page" : undefined} className="mob-tile" onClick={() => setOpen(false)}><Icon size={18} />{label}</a>
              ))}
              {canStart && <button className="mob-tile" onClick={act(start)}><Play size={18} />Start</button>}
              {running && !external && (
                <>
                  <button className="mob-tile" disabled={now.key === "starting"} onClick={act(() => confirm("restart"))}><RotateCw size={18} />Restart</button>
                  <button className="mob-tile" onClick={act(() => confirm("stop"))}><Square size={18} />Stop</button>
                </>
              )}
            </div>
          </div>
        </>
      )}
      <nav className="mob-bar" aria-label="Mobile navigation">
        {PAGES.filter(([id]) => BAR.includes(id)).map(([id, label, Icon]) => {
          const on = !open && page === id
          return (
            <a key={id} href={to(id)} aria-label={label} aria-current={on ? "page" : undefined} className="mob-tab" onClick={() => setOpen(false)}><Icon size={18} />{on && <span>{label}</span>}</a>
          )
        })}
        <button className="mob-tab" aria-label="All pages" aria-expanded={open} aria-controls="mob-sheet" aria-current={open || elsewhere ? "page" : undefined} onClick={() => setOpen(!open)}>
          {!open && elsewhere ? <><Icon size={18} /><span>{label}</span></> : <><LayoutGrid size={18} />{open && <span>All</span>}</>}
        </button>
      </nav>
    </div>
  )
}
