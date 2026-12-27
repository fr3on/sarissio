import { useState } from "react"
import type { Status } from "@/lib/studio"

const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`

/** One strip above the page while SGLang starts, so that a long first start does not look stuck. */
export function BootStrip({ boot }: { boot: NonNullable<Status["boot"]> }) {
  const [open, setOpen] = useState(false)
  const at = !boot.weights ? 0 : boot.compiling ? 1 : 2
  const steps = ["Loading the model into the card", "Compiling GPU code", "Getting ready to answer"]
  return (
    <div className="px-5 py-2.5 b-b text-[12.5px]" style={{ background: "var(--bg-canvas)" }}>
      <div className="flex items-center gap-2.5 flex-wrap">
        <span className="dot animate-pulse" style={{ width: 8, height: 8, background: "var(--accent)" }} />
        <span className="font-semibold">{steps[at]}</span>
        <span style={{ color: "var(--ink-mut)" }}>step {at + 1} of 3{at === 1 && " · first start only"}</span>
        <span className="mono ml-auto">{clock(boot.seconds)}</span>
        <button className="btn btn-sm" aria-expanded={open} onClick={() => setOpen(!open)}>Details</button>
      </div>
      {open && (
        <div className="mt-2 pl-[18px]">
          {steps.map((name, i) => (
            <div key={name} className="flex items-center gap-2.5 py-0.5" style={{ color: i === at ? "var(--ink)" : "var(--ink-mut)" }}>
              <span className="w-3.5 text-center" style={{ color: i < at ? "var(--ok)" : i === at ? "var(--accent)" : "var(--ink-mut)" }}>{i < at ? "✓" : i === at ? "●" : "○"}</span>
              {name}
              {i === 1 && boot.built > 0 && <span className="mono text-[11px]">{boot.built} pieces done</span>}
            </div>
          ))}
          <div className="mt-1.5" style={{ color: "var(--ink-mut)" }}>A first start can take 15 minutes or more. It is safe to leave this page. <a href="/logs/engine">View log</a></div>
        </div>
      )}
    </div>
  )
}
