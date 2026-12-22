import type { ReactNode } from "react"
import { Label } from "@/components/bits"
import { k } from "@/lib/format"
import { when, type Past } from "@/lib/past"
import type { Status } from "@/lib/studio"
import { gigabytes, vision } from "@/views/Models"

function Block({ title, link, href, children }: { title: string; link: string; href: string; children: ReactNode }) {
  return (
    <div className="py-4">
      <div className="flex items-center justify-between mb-2">
        <Label>{title}</Label>
        <a href={href} className="text-[11.5px] hover:underline" style={{ color: "var(--accent)" }}>{link}</a>
      </div>
      {children}
    </div>
  )
}

/** The model, how quickly it answered, and what happened lately. */
export function Extras({ status, past }: { status: Status; past: Past | null }) {
  const { engine, settings } = status
  const model = status.models.find((m) => m.file === settings.model)
  const recent = past?.requests ?? []
  const firsts = recent.flatMap((r) => (r.first === null ? [] : [r.first])).sort((a, b) => a - b)
  const failed = recent.filter((r) => !r.ok).length
  const average = recent.length ? recent.reduce((sum, r) => sum + r.total, 0) / recent.length : null
  const line = (name: string, value: ReactNode) => (
    <div className="flex justify-between gap-3 py-0.5 mono text-[11.5px]">
      <span style={{ color: "var(--ink-mut)" }}>{name}</span>
      <span>{value}</span>
    </div>
  )

  return (
    <>
      <Block title="Active model" link="Details" href={`/models/${settings.model}`}>
        <div className="flex items-center justify-between gap-2">
          <span className="mono text-[13px] font-semibold truncate">{settings.model}</span>
          <span className="mono text-[10.5px]" style={{ color: engine ? "var(--ok)" : "var(--ink-mut)" }}>● {engine ? "loaded" : "not loaded"}</span>
        </div>
        <div className="flex justify-between gap-2 mono text-[11px] mt-1" style={{ color: "var(--ink-mut)" }}>
          <span>{[k(settings.context), `${settings.seqs} slots`, model && vision(model) && "vision"].filter(Boolean).join(" · ")}</span>
          <span>{model && gigabytes(model.bytes)}</span>
        </div>
      </Block>

      <Block title="Cache & latency" link="History" href="/requests/finished">
        {line("Prefix cache hit", <span style={{ color: "var(--ok)" }}>{engine ? `${Math.round(100 * engine.prefix_hit_rate)}%` : "—"}</span>)}
        {line("Median / max TTFT", firsts.length ? <>{firsts[Math.floor(firsts.length / 2)].toFixed(2)}s <span style={{ color: "var(--ink-mut)" }}>/ {firsts.at(-1)!.toFixed(2)}s</span></> : "—")}
        {line("Avg total time", average === null ? "—" : `${average.toFixed(1)}s`)}
        {line(`Last ${recent.length} requests`, <><span style={{ color: "var(--ok)" }}>{recent.length - failed} ok</span> · <span style={{ color: failed ? "var(--err)" : "var(--ink-mut)" }}>{failed} failed</span></>)}
      </Block>

      <Block title="Recent events" link="Open logs" href="/logs">
        <div className="divide-y divide-[var(--line)]">
          {[...(past?.events ?? [])].sort((a, b) => b.t - a.t).slice(0, 4).map((e, i) => (
            <div key={i} className="py-2 mono text-[11px]">
              <div style={{ color: "var(--ink-mut)" }}>{when(e.t)}{e.outcome && <span style={{ color: "var(--ink-sec)" }}> · {e.outcome}</span>}</div>
              <div className="mt-0.5 break-words">{e.what.replace(/\bproxy\b/, "gateway")}</div>
            </div>
          ))}
        </div>
        {!past?.events.length && <div className="text-[12px]" style={{ color: "var(--ink-mut)" }}>Nothing recorded yet.</div>}
      </Block>
    </>
  )
}
