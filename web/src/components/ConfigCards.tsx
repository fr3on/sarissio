import type { Sample } from "@/lib/studio"

export type ConfigRow = [name: string, value: string, edited?: boolean]

function Rows({ rows }: { rows: ConfigRow[] }) {
  return (
    <div className="cfg-rows">
      {rows.map(([name, value, edited]) => (
        <div key={name}>
          <span>{name}</span>
          <span title={value} className={edited ? "edited" : ""}>{value}</span>
        </div>
      ))}
    </div>
  )
}

const WINDOW = 300_000

/** One measure over the last five minutes: its name, its line and what it reads now. */
function Use({ name, value, samples, pick, max }: { name: string; value: string; samples: Sample[]; pick: (s: Sample) => number | null | undefined; max: number }) {
  const now = samples.at(-1)?.at ?? 0
  // A tab just opened has little to show: the line starts at the oldest reading it holds.
  const oldest = samples.find((s) => pick(s) !== null && pick(s) !== undefined)?.at ?? now
  const span = Math.min(WINDOW, Math.max(20_000, now - oldest))
  const known = samples.flatMap((s) => {
    const v = pick(s)
    return v === null || v === undefined || now - s.at > span ? [] : [[100 - (100 * (now - s.at)) / span, 24 - (22 * Math.min(v, max)) / max]]
  })
  const hot = (known.at(-1)?.[1] ?? 24) <= 24 - 22 * 0.9
  const color = hot ? "var(--warn)" : "var(--accent)"
  // A single reading is still drawn, as a short stretch.
  const line = (known.length === 1 ? [[known[0][0] - 1, known[0][1]], known[0]] : known).map((p) => p.join(",")).join(" ")
  return (
    <div className="grid grid-cols-[72px_1fr_76px] items-center gap-3 py-1.5 text-[12px]">
      <span>{name}</span>
      <svg viewBox="0 0 100 26" preserveAspectRatio="none" className="w-full h-[26px] block" role="img" aria-label={`${name}, last five minutes`}>
        {known.length > 1 && <polygon points={`${known[0][0]},26 ${line} 100,26`} fill={color} fillOpacity="0.08" />}
        <polyline points={line} fill="none" stroke={color} strokeWidth="1.5" vectorEffect="non-scaling-stroke" />
      </svg>
      <span className="mono text-right" style={hot ? { color } : undefined}>{value}</span>
    </div>
  )
}

/** The right column of Settings: the model and three numbers large, the rest in short cards. */
export function ConfigCards({ note, external, model, edited, pending, tiles, memory, server, hardware, host, samples, graphics }: {
  /** No model or memory split to show: the engine is run elsewhere. */
  external?: boolean
  /** What the memory bar shows, when it is not the engine's own report. */
  note?: string
  samples: Sample[]
  graphics: number | null
  host?: { cpu: number | null; used: number; total: number } | null
  model: string
  edited: boolean
  pending: number
  tiles: ConfigRow[]
  memory: { total: number; parts: [name: string, gib: number, color: string][] | null }
  server: ConfigRow[]
  hardware: ConfigRow[]
}) {
  return (
    <>
      {!external && <>
      <div className="cfg-card">
        <div className="flex justify-between items-start gap-2">
          <div className="min-w-0">
            <div className="cfg-label">{pending ? "Model after applying" : "Running model"}</div>
            <div className={`mono text-[13px] font-semibold break-all ${edited ? "cfg-edited" : ""}`}>{model}</div>
          </div>
          <span className={`cfg-state ${pending ? "warn" : ""}`}>{pending ? `${pending} unsaved` : "✓ in sync"}</span>
        </div>
      </div>
      <div className="grid grid-cols-3 gap-2">
        {tiles.map(([name, value, changed]) => (
          <div key={name} className="cfg-card">
            <div className={`text-[19px] font-semibold leading-tight ${changed ? "cfg-edited" : ""}`}>{value}</div>
            <div className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{name}</div>
          </div>
        ))}
      </div>
      <div className="cfg-card">
        <div className="cfg-label">GPU memory{memory.total ? ` · ${memory.total.toFixed(1)} GiB` : ""}</div>
        {!memory.parts ? <div className="text-[12px]" style={{ color: "var(--ink-mut)" }}>The engine has not reported it.</div> : (
          <>
            <div className="cfg-bar">{memory.parts.map(([name, gib, color]) => <i key={name} style={{ flex: Math.max(0, gib), background: color }} />)}</div>
            {memory.parts.map(([name, gib, color]) => (
              <div key={name} className="flex items-center gap-2 text-[12px]">
                <i className="w-[8px] h-[8px] rounded-[2px]" style={{ background: color }} />{name}
                <span className="mono ml-auto">{gib.toFixed(1)} GiB</span>
              </div>
            ))}
            <div className="text-[11px] mt-1.5" style={{ color: "var(--ink-mut)" }}>{note ?? "As the engine reported when it last started."}</div>
          </>
        )}
      </div>
      </>}
      <div className="cfg-card">
        <div className="cfg-label">Server</div>
        <Rows rows={server} />
      </div>
      {host && (
        <div className="cfg-card">
          <div className="cfg-label">In use now</div>
          {host.cpu !== null && <Use name="Processor" value={`${host.cpu}%`} samples={samples} pick={(p) => p.cpu} max={100} />}
          <Use name="Memory" value={`${(host.used / 2 ** 30).toFixed(1)} GiB`} samples={samples} pick={(p) => p.mem} max={host.total} />
          {graphics !== null && <Use name="Graphics" value={`${graphics}%`} samples={samples} pick={(p) => p.busy} max={100} />}
        </div>
      )}
      {hardware.length > 0 && (
        <div className="cfg-card">
          <div className="cfg-label">Hardware</div>
          <Rows rows={hardware} />
        </div>
      )}
    </>
  )
}
