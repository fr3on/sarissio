import { useState } from "react"
import { Empty, Label, Seg, Table, num, td } from "@/components/bits"
import { Extras } from "@/components/Extras"
import { SlotFace } from "@/components/SlotFace"
import { RANGES, reused, usePast, when } from "@/lib/past"
import { Spark } from "@/components/Spark"
import { gb, k, secs } from "@/lib/format"
import type { Sample, Status } from "@/lib/studio"
import type { Ui } from "@/App"

const ago = (seconds: number) => {
  const s = Math.max(0, Math.round(Date.now() / 1000 - seconds))
  return s < 60 ? "just now" : s < 5400 ? `${Math.round(s / 60)} min ago` : s < 172_800 ? `${Math.round(s / 3600)} h ago` : `${Math.round(s / 86_400)} days ago`
}

// "muse-glimmer-1.5-30b-w4a8.rad" reads as "Muse Glimmer 1.5 30B": the packing is left out.
const friendly = (file: string) =>
  file
    .replace(/\.rad$/, "")
    .replace(/-(q\d+|w\d+a\d+)$/, "")
    .split("-")
    .map((word) => (/^[a-z]?\d+[a-z]$/.test(word) ? word.toUpperCase() : word.charAt(0).toUpperCase() + word.slice(1)))
    .join(" ")

export function Overview({ status, samples, ui }: { status: Status; samples: Sample[]; ui: Ui }) {
  const { gpu, engine, gateway, settings } = status
  const active = gateway?.active ?? []
  const used = engine?.kv_tokens_used ?? 0
  const total = engine?.kv_tokens_total || 1
  const running = active.reduce((sum, r) => sum + r.context, 0)
  const scale = running > used && running ? used / running : 1
  const url = `http://${status.address}/v1`
  const [range, choose] = useState(() => Number(localStorage.getItem("charts") ?? 1440))
  const setRange = (minutes: number) => (localStorage.setItem("charts", String(minutes)), choose(minutes))
  const past = usePast(range === 5 ? null : range)
  const charts = range === 5 ? samples : (past?.samples ?? [])
  const span = range * 60_000
  const finished = usePast(0, 10_000) // from the database, so it survives restarts

  return (
    <div className="grid grid-cols-1 xl:grid-cols-12 min-h-full">
      <div className="xl:col-span-8 flex flex-col b-b xl:border-b-0 xl:border-r min-w-0">
        <section className="px-7 pt-6 b-b">
          <div className="flex items-end justify-between gap-4 flex-wrap">
            <div>
              <div className="flex items-center gap-2 flex-wrap">
                <Label>Context memory in use</Label>
                {engine && <span className="text-[11px] font-medium px-2 py-[2px] rounded-full b-all" style={{ color: "var(--ink-sec)" }} title={settings.model}>{friendly(settings.model)}</span>}
              </div>
              <div className="mono text-[28px] font-semibold tracking-[-0.03em] leading-tight mt-1">
                {engine ? k(used) : "—"} <span className="text-[15px] font-normal" style={{ color: "var(--ink-mut)" }} title={engine ? `Room for ${(total / settings.context).toFixed(1)} chats of ${k(settings.context)}. A heavier model leaves less.` : undefined}>of {engine ? k(total) : "—"} tokens</span>
              </div>
            </div>
            <span className="mono text-[12px]" style={{ color: "var(--ink-sec)" }}>{Math.round((100 * used) / total)}% used</span>
          </div>

          <div className="h-[10px] rounded-[4px] overflow-hidden flex mt-4" style={{ background: "var(--bg-hover)" }} role="group" aria-label="Context memory by request">
            {active.map((r, i) => (
              <button key={i} className="ctx-slice" title={`Request ${i + 1} · about ${k(r.context)} (${r.writing ? "writing" : "reading"})`} onClick={() => ui.inspect(`Request ${i + 1}`, r)}
                style={{ width: `${(100 * r.context * scale) / total}%`, background: r.writing ? "var(--accent)" : "var(--warn)" }} />
            ))}
            <div title="Kept for later: cached chats" style={{ width: `${(100 * Math.max(0, used - running * scale)) / total}%`, background: "var(--line-strong)" }} />
          </div>
          <div className="flex items-center gap-3 flex-wrap mt-2 mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>
            {[["var(--accent)", "writing"], ["var(--warn)", "reading"], ["var(--line-strong)", "cached"]].map(([color, name]) => (
              <span key={name} className="inline-flex items-center gap-1"><span className="w-[6px] h-[6px] rounded-[1px]" style={{ background: color }} />{name}</span>
            ))}
          </div>

          <div className="grid grid-cols-2 sm:grid-cols-4 gap-x-6 gap-y-4 mt-5 py-4 b-t">
            {([
              ["GPU busy", gpu ? `${gpu.busy}%` : "—", "Radeon AI PRO R9700"],
              ["Temperature", gpu ? `${gpu.temp}°C` : "—", "Radeon AI PRO R9700"],
              ["Power", gpu ? `${gpu.watts} W` : "—", "Radeon AI PRO R9700"],
              ["VRAM", gpu ? `${gb(gpu.used)} / ${gb(gpu.total)} GB` : "—", "It always looks full: the engine reserves it"],
            ] as const).map(([name, value, help]) => (
              <div key={name} title={help}>
                <div className="text-[11px]" style={{ color: "var(--ink-mut)" }}>{name}</div>
                <div className="mono text-[15px] font-semibold mt-0.5 whitespace-nowrap">{value}</div>
              </div>
            ))}
          </div>

          <div className="py-3.5 b-t flex items-center justify-between gap-3 flex-wrap mono text-[11px]">
            <div className="flex items-center gap-3 flex-wrap">
              <span className="inline-flex items-center gap-1.5" style={{ color: "var(--ink-sec)" }}><span className="dot" style={{ width: 6, height: 6, background: ui.tone }} />{url}</span>
              <span style={{ color: "var(--ink-mut)" }}>OpenAI &amp; Anthropic compatible</span>
            </div>
            <div className="flex items-center gap-2">
              <button className="btn btn-sm" onClick={() => ui.copy(url)}>Copy URL</button>
              <button className="btn btn-sm" onClick={() => ui.settings("network")}>Agent setup</button>
            </div>
          </div>
        </section>

        <section className="b-b">
          <div className="px-7 py-3 flex items-center justify-between b-b" style={{ background: "var(--bg-subtle)" }}>
            <span className="text-[12px] font-semibold">Live requests</span>
            <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{active.length} of {settings.seqs} slots busy</span>
          </div>
          {ui.blocked ?? (
            <div className="px-7 py-6">
              {/* One box for every slot; the busy ones are filled, in the order they are listed. */}
              <div className="grid grid-cols-2 sm:grid-cols-4 2xl:grid-cols-6 gap-2">
                {Array.from({ length: Math.max(settings.seqs, active.length) }, (_, i) => {
                  const r = active[i]
                  const number = String(i + 1).padStart(2, "0")
                  if (!r)
                    return (
                      <div key={i} className="h-[72px] rounded-[8px] border border-dashed flex items-center justify-center gap-3 mono text-[10.5px]" style={{ borderColor: "var(--line-strong)", color: "var(--ink-mut)" }}>
                        <SlotFace awake={false} />
                        <span>{number} · asleep</span>
                      </div>
                    )
                  const color = r.writing ? "var(--accent)" : "var(--warn)"
                  return (
                    <button key={i} onClick={() => ui.inspect(`Request ${i + 1}`, r)} className="h-[72px] min-w-0 rounded-[8px] border p-2.5 flex flex-col justify-between text-left mono text-[10.5px] cursor-pointer" style={{ borderColor: color, background: "var(--bg-subtle)", color: "var(--ink)" }}>
                      <span className="flex items-center justify-between gap-2">
                        <span className="inline-flex items-center gap-1.5 truncate" style={{ color }}><SlotFace awake />{r.writing ? "writing" : "reading"}</span>
                        <span style={{ color: "var(--ink-mut)" }}>{r.seconds}s</span>
                      </span>
                      <span className="text-[13px] font-semibold truncate">~{k(r.context)}</span>
                      <span className="truncate" style={{ color: "var(--ink-mut)" }}>{r.messages} msg{r.removed ? ` · ${r.removed} removed` : ""}</span>
                    </button>
                  )
                })}
              </div>
              {!active.length && (
                <p className="text-[12.5px] mt-3 mb-0 text-center" style={{ color: "var(--ink-mut)" }}>
                  Waiting for requests{finished?.requests?.[0] && ` · last one ${ago(finished.requests[0].t)}`}
                </p>
              )}
            </div>
          )}
        </section>

        <section>
          <div className="px-7 py-3 flex items-center justify-between gap-3 b-b" style={{ background: "var(--bg-subtle)" }}>
            <span className="text-[12px] font-semibold">Recent finished</span>
            <a href="/requests/finished" className="text-[12px] hover:underline" style={{ color: "var(--accent)" }}>{finished && !finished.error ? `View all ${finished.total}` : "View all"}</a>
          </div>
          {!finished?.requests?.length ? <Empty title={finished ? "Nothing yet" : "Loading…"}>{finished?.error ?? "Finished requests show up here."}</Empty> : (
            <Table head={[["Time"], ["Context", true], ["Cached", true], ["Output", true], ["tok/s", true], ["TTFT", true], ["Total", true], ["Ended", true]]}>
              {finished.requests.slice(0, 15).map((r, i) => (
                <tr key={i} className="row-hover" onClick={() => ui.inspect("Finished request", r)}>
                  <td className={`${td} mono text-[11.5px] whitespace-nowrap`}>{when(r.t)}</td>
                  <td className={num}>{r.context === null ? "—" : k(r.context)}</td>
                  <td className={num} style={{ color: "var(--ok)" }}>{reused(r)}</td>
                  <td className={num}>{r.output === null ? "—" : k(r.output)}</td>
                  <td className={num}>{r.speed === null ? "—" : r.speed.toFixed(1)}</td>
                  <td className={num}>{secs(r.first, 2)}</td>
                  <td className={num}>{secs(r.total)}</td>
                  <td className={`${td} text-right text-[11.5px] font-medium whitespace-nowrap`} style={{ color: r.ok ? "var(--ok)" : "var(--err)" }}>{r.finish ?? (r.ok ? "ok" : "error")}</td>
                </tr>
              ))}
            </Table>
          )}
        </section>
      </div>

      <aside className="xl:col-span-4 px-7 py-2 flex flex-col divide-y divide-[var(--line)]" style={{ background: "var(--bg-subtle)" }}>
        <div className="py-3 flex items-center justify-between gap-2 flex-wrap">
          <Seg value={range} onChange={setRange} options={[[5, "Live"], ...RANGES]} />
          <span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{range === 5 ? "last 5 minutes" : past ? (past.error ?? `${past.total} requests${past.failed ? ` · ${past.failed} failed` : ""}`) : "Loading…"}</span>
        </div>
        <Spark label="GPU busy" samples={charts} span={span} pick={(s) => s.busy} max={100} color="var(--ok)" note="R9700" format={(v) => `${Math.round(v)}%`} />
        <Spark label="Writing speed" samples={charts} span={span} pick={(s) => s.speed} color="var(--accent)" note="decode" format={(v) => `${v.toFixed(1)} tok/s`} />
        <Spark label="Reading speed" samples={charts} span={span} pick={(s) => s.read} color="var(--warn)" note="prefill" format={(v) => `${Math.round(v).toLocaleString()} tok/s`} />
        <Spark label="Context memory" samples={charts} span={span} pick={(s) => (s.context === null ? null : (s.context * total) / 100)} max={total} color="var(--accent)" note="pool" format={(v) => k(Math.round(v))} />
        <Extras status={status} past={finished && !finished.error ? finished : null} />
      </aside>
    </div>
  )
}
