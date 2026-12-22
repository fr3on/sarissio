import type { ReactNode } from "react"
import { KINDS, type Chat, type Kind } from "@/lib/chats"

export function Seg<T extends string | number>(props: { value: T; options: [T, ReactNode][]; onChange: (v: T) => void }) {
  return (
    <div className="seg">
      {props.options.map(([value, label]) => (
        <button key={value} type="button" className={props.value === value ? "active" : ""} aria-pressed={props.value === value} onClick={() => props.onChange(value)}>
          {label}
        </button>
      ))}
    </div>
  )
}

export function Table({ head, children }: { head: [ReactNode, boolean?][]; children: ReactNode }) {
  return (
    <div className="overflow-x-auto">
      <table className="w-full text-left border-collapse">
        <thead>
          <tr className="b-b text-[11px] font-medium" style={{ color: "var(--ink-mut)" }}>
            {head.map(([name, right], i) => (
              <th key={i} className={`py-2.5 px-3 first:pl-7 last:pr-7 ${right ? "text-right" : ""}`}>
                {name}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="divide-y divide-[var(--line)]">{children}</tbody>
      </table>
    </div>
  )
}

export const td = "py-2.5 px-3 first:pl-7 last:pr-7"
export const num = `${td} mono text-[11.5px] text-right`

export function Empty({ title, children, tone }: { title: string; children?: ReactNode; tone?: string }) {
  return (
    <div className="px-7 py-12 text-center">
      <div className="text-[13.5px] font-medium" style={{ color: tone }}>{title}</div>
      <div className="text-[12px] mt-1" style={{ color: "var(--ink-mut)" }}>{children}</div>
    </div>
  )
}

export function Label({ children }: { children: ReactNode }) {
  return <div className="text-[11px] font-medium uppercase tracking-[0.06em]" style={{ color: "var(--ink-mut)" }}>{children}</div>
}

/** A chat as two strands: what was said or read above the line, what was done below. */
export function Strand({ chat, height = 26, width = 4, most = 60, onPick }: { chat: Chat; height?: number; width?: number; most?: number; onPick?: (id: string) => void }) {
  const half = Math.floor((height - 2) / 2)
  const step = Math.ceil(chat.dna.length / most) || 1 // long chats are sampled; errors always stay
  const marks = chat.dna.filter((m, i) => i % step === 0 || m[0] === "e").slice(-Math.ceil((most * 4) / 3))
  return (
    <div className="dna-wrap" style={{ height, gap: width / 2 }} aria-label="Session strand">
      <div className="dna-spine" />
      {marks.map(([kind, weight, id]) => {
        const up = kind === "u" || kind === "c"
        const [, label, color] = KINDS.find((x) => x[0] === kind)!
        const bar = <span className="dna-seg" style={{ width, height: kind === "e" ? half : Math.max(4, Math.round(weight * half)), background: color }} />
        return (
          <div key={id} title={label} className={`dna-col ${onPick ? "clickable" : ""}`} style={{ width }} onClick={onPick && ((e) => (e.stopPropagation(), onPick(id)))}>
            <div style={{ height: half, display: "flex", alignItems: "flex-end" }}>{up && bar}</div>
            <div style={{ height: 2 }} />
            <div style={{ height: half, display: "flex", alignItems: "flex-start" }}>{!up && bar}</div>
          </div>
        )
      })}
    </div>
  )
}

export function Composition({ chat }: { chat: Chat }) {
  const count = (kind: Kind) => chat.dna.filter((m) => m[0] === kind).length
  return (
    <div className="flex flex-wrap gap-x-3 gap-y-1 mono text-[10.5px]" style={{ color: "var(--ink-sec)" }}>
      {KINDS.filter(([kind]) => count(kind)).map(([kind, label, color]) => (
        <span key={kind} className="inline-flex items-center gap-1.5">
          <span className="inline-block w-[6px] h-[6px] rounded-[1px]" style={{ background: color }} />
          {label} {Math.round((100 * count(kind)) / chat.dna.length)}%
        </span>
      ))}
    </div>
  )
}
