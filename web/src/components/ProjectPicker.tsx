import { count as grouped } from "@/lib/format"
import { useState } from "react"

/** A menu of a hundred projects is no use without typing, so this one narrows as you type. */
export function ProjectPicker({ projects, value, pick, all }: { projects: [string, number][]; value: string; pick: (p: string) => void; all?: boolean }) {
  const [text, setText] = useState("")
  const [open, setOpen] = useState(false)
  const [at, setAt] = useState(0)
  const wanted = text.trim().toLowerCase()
  // Names that start with what was typed come before names that only contain it.
  const matching = projects
    .filter(([p]) => p.toLowerCase().includes(wanted))
    .sort((a, b) => Number(!a[0].toLowerCase().startsWith(wanted)) - Number(!b[0].toLowerCase().startsWith(wanted)))
  // With nothing typed, `all` puts the way back to every project on top.
  const found: [string, number][] = all && !wanted ? [["all", projects.reduce((n, [, count]) => n + count, 0)], ...matching] : matching
  const choose = (p: string) => {
    pick(p)
    setText("")
    setOpen(false)
    ;(document.activeElement as HTMLElement | null)?.blur()
  }
  const move = (by: number) => {
    const next = Math.max(0, Math.min(found.length - 1, at + by))
    setAt(next)
    document.getElementById(`pick-${next}`)?.scrollIntoView({ block: "nearest" })
  }
  return (
    <div className="pool-pick">
      <input
        type="text" dir="auto" role="combobox" aria-expanded={open} aria-controls="pick-list" aria-autocomplete="list" aria-label="Find a project"
        aria-activedescendant={open && found[at] ? `pick-${at}` : undefined}
        placeholder={all && value === "all" && !open ? "All projects" : `Find in ${projects.length} projects…`} value={open ? text : value === "all" ? "" : value}
        onFocus={() => (setOpen(true), setAt(0))}
        onBlur={() => (setOpen(false), setText(""))}
        onChange={(e) => (setText(e.target.value), setAt(0), setOpen(true))}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault()
            move(e.key === "ArrowDown" ? 1 : -1)
          } else if (e.key === "Enter" && open && found[at]) choose(found[at][0])
          else if (e.key === "Escape") e.currentTarget.blur()
        }}
      />
      {open && (
        <div id="pick-list" role="listbox" className="pool-pick-list">
          {found.map(([p, n], i) => (
            // mousedown, not click: the input's blur would close the list first
            <div key={p} id={`pick-${i}`} role="option" aria-selected={i === at} onMouseDown={(e) => e.preventDefault()} onClick={() => choose(p)} onMouseMove={() => setAt(i)}>
              <span dir="auto">{all && p === "all" ? "All projects" : p}</span>
              <span>{grouped(n)}</span>
            </div>
          ))}
          {!found.length && <p>No project matches.</p>}
        </div>
      )}
    </div>
  )
}
