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

function Use({ name, value, part }: { name: string; value: string; part: number }) {
  return (
    <div className="mt-2">
      <div className="flex justify-between gap-3 text-[12px]"><span>{name}</span><span className="mono">{value}</span></div>
      <div className="h-[6px] rounded-full overflow-hidden mt-1" style={{ background: "var(--bg-hover)" }}><div className="h-full rounded-full" style={{ width: `${Math.min(100, part * 100)}%`, background: "var(--accent)" }} /></div>
    </div>
  )
}

/** The right column of Settings: the model and three numbers large, the rest in short cards. */
export function ConfigCards({ model, edited, pending, tiles, memory, server, hardware, host }: {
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
            <div className="text-[11px] mt-1.5" style={{ color: "var(--ink-mut)" }}>As the engine reported when it last started.</div>
          </>
        )}
      </div>
      <div className="cfg-card">
        <div className="cfg-label">Server</div>
        <Rows rows={server} />
      </div>
      {host && (
        <div className="cfg-card">
          <div className="cfg-label">In use now</div>
          {host.cpu !== null && <Use name="Processor" value={`${host.cpu}%`} part={host.cpu / 100} />}
          <Use name="Memory" value={`${(host.used / 2 ** 30).toFixed(1)} of ${(host.total / 2 ** 30).toFixed(0)} GiB`} part={host.used / host.total} />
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
