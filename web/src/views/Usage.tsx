import { useEffect, useState } from "react"
import { k } from "@/lib/format"
import { zone } from "@/lib/prefs"
import { remote } from "@/lib/studio"

type Row = { t: number; who: string | null; agent: string | null; requests: number; read: number; cached: number; written: number }

const METRICS: [string, string][] = [["total", "Total"], ["new", "New input"], ["written", "Output"], ["cached", "Cached"]]
const RANGES: [number, string][] = [[1, "24h"], [7, "7d"], [30, "30d"]]
const GROUPS: ["who" | "agent", string][] = [["who", "By API key"], ["agent", "By agent"]]

const value = (r: Row, metric: string) => (metric === "total" ? r.read + r.written : metric === "new" ? r.read - r.cached : metric === "written" ? r.written : r.cached)

function Seg<T extends string | number>({ label, options, at, pick }: { label: string; options: [T, string][]; at: T; pick: (v: T) => void }) {
  return (
    <div className="seg" role="group" aria-label={label}>
      {options.map(([v, text]) => (
        <button key={v} type="button" className={at === v ? "active" : ""} aria-pressed={at === v} onClick={() => pick(v)}>{text}</button>
      ))}
    </div>
  )
}

export function Usage() {
  const [days, setDays] = useState(7)
  const [metric, setMetric] = useState("total")
  const [by, setBy] = useState<"who" | "agent">("who")
  const [rows, setRows] = useState<Row[] | null>(null)
  const [error, setError] = useState("")

  useEffect(() => {
    let stopped = false
    let timer: number
    setRows(null)
    const load = async () => {
      const reply = await remote<{ rows?: Row[] }>("history", { ledger: days * 1440 })
      if (stopped) return
      setError(reply.error ?? "")
      if (!reply.error) setRows(reply.rows ?? [])
      timer = window.setTimeout(load, 30_000)
    }
    load()
    return () => {
      stopped = true
      clearTimeout(timer)
    }
  }, [days])

  // One line an hour for a day, one a day for longer, newest first, the quiet ones too.
  const label = (seconds: number) =>
    new Date(seconds * 1000).toLocaleString([], days === 1 ? { weekday: "short", hour: "2-digit", hour12: false, timeZone: zone() } : { weekday: "short", month: "short", day: "numeric", timeZone: zone() })
  const now = Date.now() / 1000
  const lines: string[] = []
  for (let h = 0; h < days * 24; h++) {
    const l = label(now - h * 3600)
    if (!lines.includes(l)) lines.push(l)
  }
  const name = (r: Row) => r[by] || (by === "who" ? "Main or no key" : "Unknown")
  const shown = (rows ?? []).filter((r) => lines.includes(label(r.t)))
  const sum = (list: Row[]) => list.reduce((a, r) => a + value(r, metric), 0)
  const of = (c: string) => shown.filter((r) => name(r) === c)
  const columns = [...new Set(shown.map(name))].sort((a, b) => sum(of(b)) - sum(of(a)))
  const table = lines.map((line) => {
    const list = shown.filter((r) => label(r.t) === line)
    return { line, cells: columns.map((c) => sum(list.filter((r) => name(r) === c))), total: sum(list) }
  })
  const most = Math.max(1, ...table.flatMap((t) => t.cells))

  function download() {
    // A name starting like a formula stays text in a spreadsheet.
    const quote = (v: string | number) => `"${String(v).replace(/^[=+@-]/, "'$&").replace(/"/g, '""')}"`
    const csv = [[days === 1 ? "Hour" : "Day", ...columns, "Total"], ...table.map((t) => [t.line, ...t.cells, t.total])].map((l) => l.map(quote).join(",")).join("\n")
    const url = URL.createObjectURL(new Blob([csv], { type: "text/csv" }))
    Object.assign(document.createElement("a"), { href: url, download: `tokens-${metric}-${days}d.csv` }).click()
    URL.revokeObjectURL(url)
  }

  return (
    <>
      <div className="ledger-bar">
        <h2 className="b-title">Token usage</h2>
        <Seg label="Range" options={RANGES} at={days} pick={setDays} />
      </div>
      <div className="ledger-bar">
        <Seg label="Tokens counted" options={METRICS} at={metric} pick={setMetric} />
        <Seg label="Columns" options={GROUPS} at={by} pick={setBy} />
        <button className="btn btn-sm" type="button" disabled={!shown.length} onClick={download}>Export CSV</button>
      </div>
      {error && <div className="hint" style={{ color: "var(--red)" }}>{error}</div>}
      {!rows && !error && <div className="no-data">Loading…</div>}
      {rows && !shown.length && <div className="no-data">No tokens were counted in this range.</div>}
      {shown.length > 0 && (
        <div className="table-wrap">
          <table className="ledger mono">
            <thead><tr><th>{days === 1 ? "Hour" : "Day"}</th>{columns.map((c) => <th key={c}>{c}</th>)}<th>Total</th></tr></thead>
            <tbody>
              {table.map((t) => (
                <tr key={t.line}>
                  <td>{t.line}</td>
                  {t.cells.map((v, i) => <td key={columns[i]} title={v.toLocaleString()} style={v ? { background: `color-mix(in srgb, var(--accent) ${Math.round((30 * v) / most)}%, transparent)` } : undefined}>{v ? k(v) : "—"}</td>)}
                  <td title={t.total.toLocaleString()}>{t.total ? k(t.total) : "—"}</td>
                </tr>
              ))}
            </tbody>
            <tfoot><tr><td>Total</td>{columns.map((c) => <td key={c}>{k(sum(of(c)))}</td>)}<td>{k(sum(shown))}</td></tr></tfoot>
          </table>
        </div>
      )}
    </>
  )
}
