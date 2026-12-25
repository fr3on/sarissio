import { useState } from "react"
import { Seg } from "@/components/bits"
import { k } from "@/lib/format"
import type { Status } from "@/lib/studio"
import type { Ui } from "@/App"

type Choice = "auto" | "one" | "own"

/** How much chat memory the first model gets beside the second, changed where it is shown. */
export function Room({ status, ui, close }: { status: Status; ui: Ui; close: () => void }) {
  const { settings, engine } = status
  const now: Choice = settings.room ? "own" : settings.spare ? "auto" : "one"
  const [choice, setChoice] = useState<Choice>(now)
  const [own, setOwn] = useState(() => Math.round((settings.room || engine?.kv_tokens_total || 524288) / 1000))
  const room = choice === "own" ? own * 1000 : 0
  const least = Math.floor(settings.context / 1000)
  const same = choice === now && room === (settings.room || 0)
  const title = choice === "own" ? `Set chat memory to ${k(room)} tokens?` : choice === "one" ? "Keep room for one full chat only?" : "Size chat memory automatically?"
  return (
    <div className="flex items-center gap-2 flex-wrap mt-3">
      <Seg value={choice} onChange={setChoice} options={[["auto", "Automatic"], ["one", "One full chat"], ["own", "Custom"]]} />
      {choice === "own" && (
        <>
          <input type="number" className="mono w-[90px]" min={least} max={4096} step={16} value={own} onChange={(e) => setOwn(Number(e.target.value))} aria-label="Chat memory in thousands of tokens" />
          <span className="mono text-[11.5px]" style={{ color: "var(--ink-mut)" }}>k tokens, at least {least}</span>
        </>
      )}
      <button className="btn btn-sm btn-primary" disabled={same || (choice === "own" && (own < least || own > 4096))} onClick={() => ui.apply({ spare: choice !== "one", room }, title, close)}>Apply</button>
      <span className="text-[11px]" style={{ color: "var(--ink-mut)" }}>Restarts the engine a few times. Undone if a model no longer fits.</span>
    </div>
  )
}
