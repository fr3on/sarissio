export type Inspected = { title: string; data: object }

/** The panel on the right that shows one thing's fields. */
export function Drawer({ drawer, close }: { drawer: Inspected; close: () => void }) {
  return (
    <>
          <div id="drawer-backdrop" className="fixed inset-0 z-40" style={{ background: "rgba(15,17,21,0.22)" }} onClick={close} />
          <aside id="drawer" className="fixed right-0 top-[56px] bottom-0 w-[380px] max-w-full b-l z-50 flex flex-col" style={{ background: "var(--bg-canvas)" }}>
            <div className="h-[48px] px-5 b-b flex items-center justify-between shrink-0"><span className="text-[12.5px] font-semibold">{drawer.title}</span><button className="btn btn-sm" onClick={close}>Close</button></div>
            <div className="flex-1 overflow-auto p-5 text-[12px] divide-y divide-[var(--line)]">
              {Object.entries(drawer.data).map(([key, value]) => (
                <div key={key} className="flex justify-between gap-4 py-2"><span style={{ color: "var(--ink-mut)" }}>{key}</span><span className="mono break-all text-right">{String(value ?? "—")}</span></div>
              ))}
            </div>
          </aside>
    </>
  )
}
