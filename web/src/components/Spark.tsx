import { useState } from "react"
import type { Sample } from "@/lib/studio"

export function Spark(props: { label: string; samples: Sample[]; pick: (s: Sample) => number | null; format: (v: number) => string; color: string; note: string; span: number; max?: number; tile?: boolean }) {
  const { label, pick: value, format, color, note, span, max, tile } = props
  const now = props.samples.at(-1)?.at ?? 0
  // A moment with no value for this chart (say, the card before sampling began) is skipped.
  const samples = props.samples.filter((s) => value(s) !== null)
  const pick = (s: Sample) => value(s) ?? 0
  const [at, setAt] = useState<number | null>(null)
  // The axis starts at the oldest value held when that is newer than the chosen range.
  const held = now - (props.samples[0]?.at ?? now)
  const first = (span ? Math.min(span, Math.max(held, 300_000)) : held) || 1
  const top = max ?? Math.max(10, ...samples.map(pick)) * 1.15
  const x = (s: Sample) => 360 - (360 * (now - s.at)) / first
  const y = (v: number) => 56 - (Math.min(top, v) / top) * 48
  const shown = at === null ? samples.at(-1) : samples[at]
  // A stretch with nothing recorded (server off) is left empty, not drawn across.
  const gap = Math.max(150_000, (first / 300) * 3)
  const lines: Sample[][] = []
  samples.forEach((s, i) => (i && s.at - samples[i - 1].at <= gap ? lines.at(-1)!.push(s) : lines.push([s])))
  const values = samples.map(pick)
  const range = values.length ? `${format(Math.min(...values))} – ${format(Math.max(...values))}` : ""
  const points = (line: Sample[]) => line.map((s) => `${x(s).toFixed(1)},${y(pick(s)).toFixed(1)}`).join(" ")
  const clock = (ms: number) => new Date(ms).toLocaleString([], { ...(first > 86_400_000 ? { month: "short", day: "numeric" } : {}), hour: "2-digit", minute: "2-digit", hour12: false })

  return (
    <div className={tile ? "b-all rounded-lg px-2.5 py-2 min-w-0" : "py-4"} style={tile ? { background: "var(--bg)" } : undefined} title={tile ? [note, range].filter(Boolean).join(" · ") : undefined}>
      <div className={tile ? "mb-1.5" : "flex items-baseline justify-between mb-2"}>
        <span className={tile ? "block text-[11px] truncate" : "text-[12px] font-medium"} style={{ color: "var(--ink-sec)" }}>{tile && at !== null && shown ? clock(shown.at) : label}</span>
        <span className={tile ? "block mono text-[14px] font-semibold truncate" : "mono text-[12px] font-semibold"} style={{ color: tile ? undefined : color }}>{shown ? format(pick(shown)) : "—"}</span>
      </div>
      <svg
        viewBox="0 0 360 62"
        preserveAspectRatio="none"
        className={`w-full ${tile ? "h-[24px]" : "h-[58px]"} block cursor-crosshair`}
        role="img"
        aria-label={label}
        onPointerMove={(e) => {
          const box = e.currentTarget.getBoundingClientRect()
          const want = (360 * (e.clientX - box.left)) / box.width
          let best = 0
          samples.forEach((s, i) => Math.abs(x(s) - want) < Math.abs(x(samples[best]) - want) && (best = i))
          setAt(samples.length ? best : null)
        }}
        onPointerLeave={() => setAt(null)}
      >
        <line x1="0" x2="360" y1="20" y2="20" stroke="var(--line)" strokeWidth="0.7" />
        <line x1="0" x2="360" y1="41" y2="41" stroke="var(--line)" strokeWidth="0.7" />
        {lines.map((line, i) => line.length > 1 && (
          <polygon key={i} points={`${x(line[0])},62 ${points(line)} ${x(line.at(-1)!)},62`} fill={color} fillOpacity="0.07" />
        ))}
        {lines.map((line, i) => (
          // A value on its own is a dot: the same place twice, with a wide round end.
          <polyline key={i} points={points(line.length > 1 ? line : [line[0], line[0]])} fill="none" stroke={color} strokeWidth={line.length > 1 ? 1.6 : 4} strokeLinecap="round" vectorEffect="non-scaling-stroke" />
        ))}
        {at !== null && shown && <line x1={x(shown)} x2={x(shown)} y1="0" y2="62" stroke="var(--ink)" strokeDasharray="2 2" opacity="0.55" />}
      </svg>
      {!tile && <div className="flex justify-between mono text-[10px] mt-1" style={{ color: "var(--ink-mut)" }}>
        <span>{now ? clock(now - first) : ""}</span>
        <span>{at !== null && shown ? clock(shown.at) : [note, range].filter(Boolean).join(" · ")}</span>
        <span>now</span>
      </div>}
    </div>
  )
}
