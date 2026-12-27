import type { ReactNode } from "react"

/** A titled box of settings. */
export function Group({ title, help, footer, children }: { title: string; help?: string; footer?: ReactNode; children: ReactNode }) {
  return (
    <section className="rounded-[10px] b-all overflow-hidden" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-5 py-4 b-b" style={{ background: "var(--bg-subtle)" }}>
        <h2 className="text-[14px] font-semibold tracking-[-0.015em] m-0">{title}</h2>
        {help && <p className="text-[12px] mt-0.5 mb-0" style={{ color: "var(--ink-mut)" }}>{help}</p>}
      </div>
      <div className="divide-y">{children}</div>
      {footer && <div className="px-5 py-3 b-t flex items-center justify-between gap-3 flex-wrap text-[12px]" style={{ background: "var(--bg-subtle)" }}>{footer}</div>}
    </section>
  )
}

export function Row({ title, help, children }: { title: ReactNode; help?: string; children: ReactNode }) {
  return (
    <div className="px-5 py-4 flex items-center justify-between gap-4 flex-wrap">
      <div className="min-w-[180px] flex-1">
        <div className="text-[13px] font-medium">{title}</div>
        {help && <div className="text-[12px] mt-0.5" style={{ color: "var(--ink-mut)" }}>{help}</div>}
      </div>
      <div className="flex items-center gap-2 flex-wrap">{children}</div>
    </div>
  )
}

export const Mono = ({ children }: { children: ReactNode }) => <span className="mono text-[12px]">{children}</span>
