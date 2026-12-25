import { count as grouped } from "@/lib/format"
import { ChevronDown, ChevronUp, X } from "lucide-react"
import { useEffect, type ReactNode } from "react"

/** The panel beside a table: one row's details, with arrows to move between rows. */
export function Inspector(props: { head: ReactNode; place: string; rows: [string, ReactNode][]; lead?: ReactNode; onStep: (by: number) => void; onClose: () => void; children?: ReactNode }) {
  const { head, place, rows, lead, onStep, onClose, children } = props
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose()
      else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
        e.preventDefault()
        onStep(e.key === "ArrowUp" ? -1 : 1)
      }
    }
    addEventListener("keydown", keys)
    return () => removeEventListener("keydown", keys)
  }, [onStep, onClose])
  const button = "btn btn-sm h-[26px] w-[26px] p-0"
  return (
    <aside className="xl:col-span-4 b-t xl:border-t-0 xl:border-l flex flex-col min-h-0 overflow-auto" style={{ borderColor: "var(--line)", background: "var(--bg-subtle)" }}>
      <div className="px-5 py-3 b-b flex items-center justify-between gap-2 shrink-0" style={{ background: "var(--bg-canvas)" }}>
        <div className="flex items-center gap-2 min-w-0">{head}<span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{place}</span></div>
        <div className="flex items-center gap-1">
          <button className={button} aria-label="Previous" onClick={() => onStep(-1)}><ChevronUp size={12} /></button>
          <button className={button} aria-label="Next" onClick={() => onStep(1)}><ChevronDown size={12} /></button>
          <button className={button} aria-label="Close" onClick={onClose}><X size={12} /></button>
        </div>
      </div>
      <div className="p-5 flex flex-col gap-4">
        {lead}
        <div className="divide-y text-[12px] b-t b-b" style={{ borderColor: "var(--line)" }}>
          {rows.map(([name, value]) => (
            <div key={name} className="flex justify-between gap-3 py-2">
              <span style={{ color: "var(--ink-mut)" }}>{name}</span>
              <span className="mono text-right break-all">{value}</span>
            </div>
          ))}
        </div>
        {children}
      </div>
    </aside>
  )
}

export function Pill(props: { on: boolean; label: string; count: number; dot?: string; onClick: () => void }) {
  const { on, label, count, dot, onClick } = props
  return (
    <button onClick={onClick} aria-pressed={on} className="h-[28px] px-2.5 rounded-full b-all inline-flex items-center gap-1.5 text-[11.5px] font-medium cursor-pointer"
      style={on ? { background: "var(--ink)", color: "var(--bg-canvas)", borderColor: "var(--ink)" } : { background: "var(--bg-canvas)", color: "var(--ink-sec)" }}>
      {dot && <span className="dot" style={{ width: 6, height: 6, background: on ? "currentColor" : dot }} />}
      {label}<span className="mono text-[10.5px]" style={{ opacity: 0.7 }}>{grouped(count)}</span>
    </button>
  )
}
