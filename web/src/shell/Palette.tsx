import { Search as SearchIcon } from "lucide-react"

export type Command = { label: string; hint: string; run: () => void }

/** Jump to a page, a chat or an action (⌘K). */
export function Palette({ text: palette, setText, all }: { text: string; setText: (text: string | null) => void; all: Command[] }) {
  const commands = all.filter((c) => `${c.label} ${c.hint}`.toLowerCase().includes(palette.toLowerCase())).slice(0, 12)
  const runCommand = (c: Command) => (setText(null), c.run())
  return (
        <div id="palette-backdrop" className="fixed inset-0 z-50 flex items-start justify-center pt-[13vh]" style={{ background: "rgba(14,15,18,0.34)" }} onClick={(e) => e.target === e.currentTarget && setText(null)}>
          <div className="w-[480px] max-w-[92vw] rounded-[10px] overflow-hidden b-all" style={{ background: "var(--bg-canvas)", boxShadow: "0 20px 50px rgba(0,0,0,0.22)" }}>
            <div className="p-3 b-b flex items-center gap-2.5">
              <SearchIcon size={14} style={{ color: "var(--ink-mut)" }} />
              <input id="palette-input" type="text" autoFocus value={palette} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === "Enter" && commands[0] && runCommand(commands[0])} placeholder="Jump to page, session, or action..." className="flex-1 text-[13px]" style={{ outline: "none" }} />
              <span className="kbd">ESC</span>
            </div>
            <div className="max-h-[320px] overflow-auto divide-y divide-[var(--line)]">
              {commands.map((c, i) => (
                <button key={i} className="w-full px-3.5 py-2 flex justify-between gap-3 text-left text-[12px] row-hover border-0 bg-transparent" style={{ color: "var(--ink)" }} onClick={() => runCommand(c)}>
                  <span dir="auto" className="truncate">{c.label}</span><span className="mono text-[10.5px] shrink-0" style={{ color: "var(--ink-mut)" }}>{c.hint}</span>
                </button>
              ))}
            </div>
          </div>
        </div>
  )
}
