import { useState, type ReactNode } from "react"
import { count } from "@/lib/format"
import { KINDS, type Chat, type Kind } from "@/lib/chats"

/** `off` are choices shown but not to be had here. */
export function Seg<T extends string | number>(props: { value: T; options: [T, ReactNode][]; onChange: (v: T) => void; off?: T[] }) {
  return (
    <div className="seg">
      {props.options.map(([value, label]) => (
        <button key={value} type="button" className={props.value === value ? "active" : ""} aria-pressed={props.value === value} disabled={props.off?.includes(value)} onClick={() => props.onChange(value)}>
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

/** `icon` and `action` make it the placeholder of a page that has nothing yet. */
export function Empty({ title, children, tone, icon, action }: { title: string; children?: ReactNode; tone?: string; icon?: ReactNode; action?: ReactNode }) {
  return (
    <div className={icon ? "mx-7 my-7 px-7 py-16 text-center rounded-[14px] border border-dashed" : "px-7 py-12 text-center"} style={icon ? { borderColor: "var(--line-strong)" } : undefined}>
      {icon && <div className="mx-auto mb-4 w-[44px] h-[44px] rounded-[12px] grid place-items-center" style={{ background: "var(--bg-hover)", color: "var(--ink-mut)" }}>{icon}</div>}
      <div className="text-[13.5px] font-medium" style={{ color: tone }}>{title}</div>
      <div className="text-[12px] mt-1" style={{ color: "var(--ink-mut)" }}>{children}</div>
      {action && <div className="mt-4 flex justify-center gap-2">{action}</div>}
    </div>
  )
}

export function Label({ children }: { children: ReactNode }) {
  return <div className="text-[11px] font-medium uppercase tracking-[0.06em]" style={{ color: "var(--ink-mut)" }}>{children}</div>
}

/** A chat as two strands: what was said or read above the line, what was done below. */
export function Strand({ chat, height = 26, width = 4, most = 60, onPick }: { chat: Chat; height?: number; width?: number; most?: number; onPick?: (id: string) => void }) {
  const half = Math.floor((height - 2) / 2)
  // Long chats are sampled evenly, so the strip covers the whole chat and errors keep their true share.
  const step = Math.ceil(chat.dna.length / most) || 1
  const marks = chat.dna.filter((_, i) => i % step === 0)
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

/** The whole chat from start to end, in up to 90 slices: what happened, where the prompts and errors are. */
export function Activity({ chat, current, onPick }: { chat: Chat; current: string; onPick: (id: string) => void }) {
  const [hover, setHover] = useState<number | null>(null)
  const size = Math.ceil(chat.dna.length / 90) || 1
  const slices = Array.from({ length: Math.ceil(chat.dna.length / size) }, (_, i) => {
    const marks = chat.dna.slice(i * size, (i + 1) * size)
    const sum = (kinds: Kind[]) => marks.reduce((n, m) => n + (kinds.includes(m[0]) ? m[1] : 0), 0)
    const of = (kind: Kind) => marks.filter((m) => m[0] === kind)
    return { marks, parts: [sum(["t"]), sum(["a", "c"]), sum(["u"])], prompts: of("u"), errors: of("e"), tools: of("t") }
  })
  const top = Math.max(0.001, ...slices.map((s) => s.parts.reduce((a, b) => a + b, 0)))
  // Error marks are shaded against the worst slice, so the bad stretches stand out.
  const worst = Math.max(1, ...slices.map((s) => s.errors.length))
  // A click goes to what matters most in the slice: an error, then a prompt, then its start.
  const go = (s: (typeof slices)[number]) => onPick((s.errors[0] ?? s.prompts[0] ?? s.marks[0])[2])
  const at = hover === null ? null : slices[hover]
  return (
    <div onMouseLeave={() => setHover(null)}>
      <div className="act">
        {slices.map((s, i) => (
          <button key={s.marks[0][2]} type="button" aria-label={`Part ${i + 1} of ${slices.length}`} className={s.marks.some((m) => m[2] === current) ? "on" : ""} onMouseEnter={() => setHover(i)} onFocus={() => setHover(i)} onClick={() => go(s)}>
            <span className="act-dot">{s.prompts.length > 0 && <b />}</span>
            <span className="act-bar">
              {s.parts.map((n, j) => <i key={j} style={{ height: `${(100 * n) / top}%`, background: ["var(--dna-tool)", "var(--dna-asst)", "var(--dna-user)"][j] }} />)}
            </span>
            <span className="act-err" style={s.errors.length ? { background: "var(--dna-err)", opacity: 0.35 + 0.65 * (s.errors.length / worst) ** 2 } : undefined} />
          </button>
        ))}
      </div>
      <div className="flex justify-between mono text-[10.5px] mt-1.5" style={{ color: "var(--ink-mut)" }}>
        <span>start</span>
        <span>
          {at ? `${count(at.marks.length)} records · ${count(at.tools.length)} tool · ${count(at.prompts.length)} prompt · ${count(at.errors.length)} error` : "click a slice to jump"}
        </span>
        <span>end</span>
      </div>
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
