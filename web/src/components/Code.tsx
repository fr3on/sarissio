import { useState } from "react"
import { copyText } from "@/lib/api"

/** A command to run somewhere else: click it or the button to copy it. */
export function Code({ text }: { text: string }) {
  const [said, setSaid] = useState("Copy")
  const copy = () =>
    copyText(text).then(
      () => (setSaid("Copied"), setTimeout(() => setSaid("Copy"), 2000)),
      () => setSaid("Select it"),
    )
  return (
    <div className="flex items-start gap-2">
      <pre onClick={copy} title="Click to copy" className="flex-1 min-w-0 mono text-[11.5px] p-3 rounded-[6px] b-all m-0 overflow-x-auto cursor-pointer" style={{ background: "var(--bg-subtle)" }}>{text}</pre>
      <button type="button" className="btn btn-sm shrink-0" onClick={copy}>{said}</button>
    </div>
  )
}
