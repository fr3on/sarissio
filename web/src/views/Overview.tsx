import { scheme } from "@/lib/scheme"
import { useCard } from "@/lib/card"
import { useState } from "react"
import { Inbox } from "lucide-react"
import { Empty, Label, Seg, Table, num, td } from "@/components/bits"
import { BaseLogo } from "@/components/BaseLogo"
import { Extras } from "@/components/Extras"
import { Room } from "@/components/Room"
import { SlotFace } from "@/components/SlotFace"
import { RANGES, reused, usePast, when } from "@/lib/past"
import { Spark } from "@/components/Spark"
import { gb, k, secs, count } from "@/lib/format"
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
    .replace(/-(i?q\d+r?|w\d+a\d+)(-.*)?$/, "") // q4, iq4r-v4, w4a8 and what follows
    .split("-")
    .map((word) => (/^[a-z]?\d+[a-z]$/.test(word) ? word.toUpperCase() : word.charAt(0).toUpperCase() + word.slice(1)))
    .join(" ")

/** One of the two loaded models: what it does, what it holds, and what it is doing now. */
function Half({ base, name, job, state, detail, busy }: { base: string; name: string; job: string; state: string; detail: string; busy: boolean }) {
  return (
    <div className="flex flex-wrap items-center gap-3 px-7 py-4 min-w-0 flex-1 basis-[280px] b-r" style={{ background: busy ? "var(--bg-hover)" : undefined }}>
      <BaseLogo base={base} name={name} size="size-9" />
      <div className="min-w-0">
        <div className="text-[14px] font-semibold truncate">{name}</div>
        <div className="text-[11px] mt-0.5" style={{ color: "var(--ink-mut)" }}>{job}</div>
      </div>
      <div className="ml-auto text-right mono text-[11px]" style={{ color: "var(--ink-mut)" }}>
        <div className="text-[12px] font-semibold" style={{ color: busy ? "var(--accent)" : "var(--ok)" }}>{state}</div>
        {detail}
      </div>
    </div>
  )
}

export function Overview({ status, samples, ui }: { status: Status; samples: Sample[]; ui: Ui }) {
  const gpuCard = useCard()
  const { gpu, engine, gateway, settings } = status
  const active = gateway?.active ?? []
  const used = engine?.kv_tokens_used ?? 0
  const total = engine?.kv_tokens_total || 1
  const running = active.reduce((sum, r) => sum + r.context, 0)
  const scale = running > used && running ? used / running : 1
  const url = `${scheme(status)}://${status.address}/v1`
  const mixed = status.models.find((m) => m.file === settings.second)
  const held = (name: string) => (engine?.vram?.[name] ? ` · ${(engine.vram[name] / 2 ** 30).toFixed(1)} GB` : "")
  const decisions = gateway?.decisions
  const since = decisions?.ago
  const decided = !decisions?.total ? "nothing asked yet" : `${count(decisions.total)} decided${since == null ? "" : ` · ${since < 60 ? `${since}s` : `${Math.round(since / 60)} min`} ago`}`
  const [range, choose] = useState(() => Number(localStorage.getItem("charts") ?? 1440))
  const setRange = (minutes: number) => (localStorage.setItem("charts", String(minutes)), choose(minutes))
  const past = usePast(range === 5 ? null : range)
  const charts = range === 5 ? samples : (past?.samples ?? [])
  const span = range * 60_000
  const finished = usePast(0, 10_000) // from the database, so it survives restarts
  const [sizing, setSizing] = useState(false)
  // Only two models on a card leave anything to choose.
  const sizable = !!mixed && !!engine && settings.split !== "each"

  return (
    <div className="grid grid-cols-1 xl:grid-cols-12 min-h-full">
      <div className="xl:col-span-8 flex flex-col b-b xl:border-b-0 xl:border-r min-w-0">
        <section className="px-7 pt-6 b-b">
          {engine && (
            <div className="flex flex-wrap -mx-7 -mt-6 mb-5 b-b">
              <Half base={status.models.find((m) => m.file === settings.model)?.base ?? ""} name={friendly(settings.model)} job={`Writes${held("qwen4")}`} busy={!!active.length} state={active.length ? "Working" : "Ready"} detail={`${active.length} of ${settings.seqs} slots busy`} />
              {mixed && <Half base={mixed.base} name={mixed.base.split("/").pop() || friendly(mixed.file)} job={`Decides${held("d1")}`} busy={!!decisions?.running} state={decisions?.running ? "Deciding" : "Ready"} detail={decided} />}
            </div>
          )}
          <div className="flex items-end justify-between gap-4 flex-wrap">
            <div>
              <Label>Context memory in use</Label>
              <div className="mono text-[28px] font-semibold tracking-[-0.03em] leading-tight mt-1">
                {engine ? k(used) : "—"} <span className="text-[15px] font-normal" style={{ color: "var(--ink-mut)" }} title={engine ? `Room for ${(total / settings.context).toFixed(1)} chats of ${k(settings.context)}. A heavier model leaves less.` : undefined}>of {engine ? k(total) : "—"} tokens</span>
                {sizable && <button className="btn btn-sm ml-3 align-middle font-sans tracking-normal" aria-expanded={sizing} onClick={() => setSizing(!sizing)}>{sizing ? "Close" : "Change size"}</button>}
              </div>
            </div>
            <span className="mono text-[12px]" style={{ color: "var(--ink-sec)" }}>{Math.round((100 * used) / total)}% used</span>
          </div>

          {sizable && sizing && <Room status={status} ui={ui} close={() => setSizing(false)} />}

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
              ["GPU busy", gpu ? `${gpu.busy}%` : "—", gpuCard.name],
              ["Temperature", gpu ? `${gpu.temp}°C` : "—", gpuCard.name],
              ["Power", gpu ? `${gpu.watts} W` : "—", gpuCard.name],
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
            <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{!ui.blocked && !active.length && `Waiting for requests${finished?.requests?.[0] ? ` · last one ${ago(finished.requests[0].t)}` : ""} · `}{active.length} of {settings.seqs} slots busy</span>
          </div>
          {ui.blocked ?? (
            <div className="px-7 py-6">
              {/* One tile for every slot; the busy ones are filled, in the order they are listed. */}
              <div className="grid grid-cols-4 sm:grid-cols-6 lg:grid-cols-8 gap-1.5">
                {Array.from({ length: Math.max(settings.seqs, active.length) }, (_, i) => {
                  const r = active[i]
                  const number = String(i + 1).padStart(2, "0")
                  const tile = "h-[46px] min-w-0 rounded-[8px] border flex items-center gap-1.5 px-2 mono text-[10.5px]"
                  if (!r)
                    return (
                      <div key={i} title={`Slot ${number}: asleep`} className={`${tile} border-dashed`} style={{ borderColor: "var(--line-strong)", color: "var(--ink-mut)" }}>
                        <SlotFace awake={false} />
                        <span>{number}</span>
                      </div>
                    )
                  const color = r.writing ? "var(--accent)" : "var(--warn)"
                  const what = r.writing ? "writing" : "reading"
                  return (
                    <button key={i} onClick={() => ui.inspect(`Request ${i + 1}`, r)} className={`${tile} text-left cursor-pointer`} style={{ borderColor: color, background: "var(--bg-subtle)", color: "var(--ink)" }}
                      title={`Slot ${number}: ${what} for ${r.seconds}s · about ${k(r.context)} · ${r.messages} msg${r.removed ? ` · ${r.removed} removed` : ""}`}>
                      <span style={{ color }}><SlotFace awake /></span>
                      <span className="min-w-0 leading-tight">
                        <span className="block truncate" style={{ color }}>{number}</span>
                        <span className="block truncate" style={{ color: "var(--ink-mut)" }}>~{k(r.context)}</span>
                      </span>
                    </button>
                  )
                })}
              </div>
            </div>
          )}
        </section>

        <section>
          <div className="px-7 py-3 flex items-center justify-between gap-3 b-b" style={{ background: "var(--bg-subtle)" }}>
            <span className="text-[12px] font-semibold">Recent finished</span>
            <a href="/requests/finished" className="text-[12px] hover:underline" style={{ color: "var(--accent)" }}>{finished && !finished.error ? `View all ${count(finished.total)}` : "View all"}</a>
          </div>
          {!finished?.requests?.length ? <Empty title={finished ? "Nothing yet" : "Loading…"} icon={<Inbox size={20} />}>{finished?.error ?? "Finished requests show up here."}</Empty> : (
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
          <span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{range === 5 ? "last 5 minutes" : past ? (past.error ?? `${count(past.total)} requests${past.failed ? ` · ${count(past.failed)} failed` : ""}`) : "Loading…"}</span>
        </div>
        <div className="grid grid-cols-2 gap-2 py-3.5">
          <Spark tile label="GPU busy" samples={charts} span={span} pick={(s) => s.busy} max={100} color="var(--ok)" note={gpuCard.short} format={(v) => `${Math.round(v)}%`} />
          <Spark tile label="Writing" samples={charts} span={span} pick={(s) => s.speed} color="var(--accent)" note="decode" format={(v) => `${v.toFixed(1)} tok/s`} />
          <Spark tile label="Reading" samples={charts} span={span} pick={(s) => s.read} color="var(--warn)" note="prefill" format={(v) => `${Math.round(v).toLocaleString()} tok/s`} />
          <Spark tile label="Context" samples={charts} span={span} pick={(s) => (s.context === null ? null : (s.context * total) / 100)} max={total} color="var(--accent)" note="pool" format={(v) => k(Math.round(v))} />
        </div>
        <Extras status={status} past={finished && !finished.error ? finished : null} />
      </aside>
    </div>
  )
}
