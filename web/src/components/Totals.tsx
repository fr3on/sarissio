import { k, secs, count as grouped } from "@/lib/format"
import { totals, type Recorded } from "@/lib/past"

export function Totals({ requests }: { requests: Recorded[] }) {
  const t = totals(requests)
  const items = [
    ["Requests", grouped(requests.length)],
    ["Tokens read", k(t.read)],
    ["Tokens written", k(t.written)],
    ["From cache", t.cached === null ? "—" : `${Math.round(100 * t.cached)}%`],
    ["Writing speed", t.speed === null ? "—" : `${t.speed.toFixed(1)} tok/s`],
    ["First token (median)", secs(t.first, 2)],
  ]
  return (
    <div className="px-6 md:px-8 py-3 b-b grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-x-6 gap-y-2 shrink-0">
      {items.map(([name, value]) => (
        <div key={name}>
          <div className="text-[11px]" style={{ color: "var(--ink-mut)" }}>{name}</div>
          <div className="mono text-[15px] font-semibold mt-0.5">{value}</div>
        </div>
      ))}
    </div>
  )
}
