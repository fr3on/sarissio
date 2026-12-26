import type { ReactNode } from "react"
import { k } from "@/lib/format"
import type { Arch } from "@/lib/studio"

const PLAIN = "color-mix(in srgb, var(--accent) 22%, transparent)"
const BOX = "rounded-[8px] p-3 min-w-0"
const SURFACE = { background: "var(--bg-canvas)", border: "1px solid var(--line)" }
const MUTED = { color: "var(--ink-mut)" }

function Fact({ name, value, note }: { name: string; value: ReactNode; note: string }) {
  return (
    <div className={BOX} style={SURFACE}>
      <div className="text-[11px]" style={MUTED}>{name}</div>
      <div className="mono text-[15px] font-semibold mt-0.5">{value}</div>
      <div className="text-[11px]" style={MUTED}>{note}</div>
    </div>
  )
}

function Key({ style, children }: { style: React.CSSProperties; children: ReactNode }) {
  return (
    <span className="inline-flex items-center gap-1.5">
      <span className="inline-block w-[10px] h-[10px] rounded-[2px]" style={style} />{children}
    </span>
  )
}

/** What the model file says it is made of. `served` is the context the server offers. */
export function Architecture({ arch, served, guess }: { arch: Arch; served: number; guess?: number }) {
  const { layers, attention_every: every, lookup_layer: lookup, draft_layers: drafts, drafter_layers: drafter } = arch
  if (!layers) return null
  const numbers = Array.from({ length: Math.min(layers, 200) }, (_, i) => i + 1)
  const attends = (layer: number) => every > 0 && layer % every === 0
  const attention = numbers.filter(attends).length
  const head = { border: "2px dashed var(--ink-mut)" }

  return (
    <section aria-label="Architecture" className="min-w-0 flex flex-col gap-3">
      <h2 className="text-[11px] font-medium uppercase tracking-[0.06em] m-0" style={MUTED}>Architecture · {arch.family}</h2>
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
        <Fact name="Layers" value={drafts ? `${layers} + ${drafts}` : layers} note={drafts ? "trunk + draft head" : drafter ? `plus a ${drafter}-layer drafter` : "in the model"} />
        {arch.experts > 0 && <Fact name="Experts per layer" value={`${arch.used} of ${arch.experts}`} note="picked per token" />}
        <Fact name="Hidden size" value={arch.width.toLocaleString("en-US")} note={`${arch.heads} attention heads`} />
        {arch.context > 0 && <Fact name="Trained context" value={k(arch.context)} note={`served here: ${k(served)}`} />}
      </div>

      {every > 0 && (
        <div className={BOX} style={SURFACE}>
          <div className="flex items-end gap-[2px]" role="img"
            aria-label={`${layers} layers, attention on ${attention}${drafts ? ", and a draft head" : ""}`}>
            {numbers.map((layer) => (
              <span key={layer} className="h-[34px] flex-1 rounded-[3px]"
                title={`Layer ${layer}: ${attends(layer) ? "attention" : "state-space"}${layer === lookup ? ", n-gram lookup" : ""}`}
                style={{ background: attends(layer) ? "var(--accent)" : PLAIN, outline: layer === lookup ? "2px solid var(--ink)" : undefined }} />
            ))}
            {drafts > 0 && <span className="h-[34px] w-[20px] ml-2 rounded-[3px]" style={head} title="Draft head" />}
          </div>
          <div className="flex flex-wrap gap-x-4 gap-y-1 mt-3 text-[11.5px]" style={MUTED}>
            <Key style={{ background: PLAIN }}>State-space, {layers - attention}</Key>
            <Key style={{ background: "var(--accent)" }}>Attention, {attention} (every {every}th)</Key>
            {lookup > 0 && <Key style={{ border: "2px solid var(--ink)" }}>N-gram lookup, layer {lookup}</Key>}
            {drafts > 0 && <Key style={head}>Draft head</Key>}
          </div>
        </div>
      )}

      <div className="text-[12px]" style={MUTED}>
        {drafts > 0 && `This file has a draft head, which guesses the next tokens${guess ? `, ${guess} at a time` : ""}. `}
        {drafter > 0 && `This file carries a separate ${drafter}-layer drafter, which guesses the next tokens. `}
        {/* Only this family is known to record its head, so only there can it be said to be missing. */}
        {!drafts && !drafter && arch.family === "qwen4exp" && "This file has no draft head. "}
        {arch.streams > 0 && `Each layer keeps ${arch.streams} residual streams.`}
      </div>
    </section>
  )
}
