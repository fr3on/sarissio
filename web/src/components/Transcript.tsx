import { useState, type RefObject } from "react"
import { count } from "@/lib/format"
import { Markdown } from "@/components/Markdown"
import type { Row } from "@/lib/api"
import type { Chat, Kind } from "@/lib/chats"

export const failed = (r: Row) => r.who.endsWith("error") || r.text.includes("\nfailed: ")
const isStep = (r: Row) => r.who.endsWith("tool") || r.who.endsWith("error")

/** What kind of step a tool record is, read from how history writes it. */
function verb(r: Row): [string, string] {
  const first = r.text.split("\n")[0]
  if (r.who.endsWith("error")) return ["error", first.replace(/^failed: /, "")]
  if (first.startsWith("ran: ")) return ["ran", first.slice(5)]
  if (first.startsWith("edited ")) return ["edit", first.slice(7)]
  if (first.startsWith("asked")) return ["ask", first.replace(/^asked[^:]*: /, "")]
  return ["tool", first]
}

/** Claude chats save a failure as its own record, so their command rows carry no outcome. */
function outcome(r: Row): [string, string] {
  if (failed(r)) return ["✗", "var(--err)"]
  return r.id.startsWith("cc:") ? ["·", "var(--ink-mut)"] : ["✓", "var(--ok)"]
}

function copy(text: string) {
  // The clipboard API needs https or localhost, and this page is often served over plain http.
  if (navigator.clipboard) return void navigator.clipboard.writeText(text)
  const box = document.body.appendChild(Object.assign(document.createElement("textarea"), { value: text }))
  box.select()
  document.execCommand("copy")
  box.remove()
}

function Step({ row, open }: { row: Row; open: boolean }) {
  const [copied, setCopied] = useState(false)
  const [kind, line] = verb(row)
  return (
    <details className="step" open={open || undefined}>
      <summary>
        <span style={{ color: outcome(row)[1] }}>{outcome(row)[0]}</span>
        <span style={{ color: "var(--ink-mut)" }}>{kind}</span>
        <span className="step-line" dir="auto">{line}</span>
        <span style={{ color: "var(--ink-mut)" }}>{row.date.slice(11)}</span>
      </summary>
      <div className="step-body">
        <pre dir="auto">{row.text}</pre>
        <button type="button" onClick={() => (copy(row.text), setCopied(true))}>{copied ? "Copied" : "Copy"}</button>
      </div>
    </details>
  )
}

function Work({ rows, current, all, mark }: { rows: Row[]; current: string; all: boolean | null; mark: RefObject<HTMLDivElement | null> }) {
  const here = rows.some((r) => r.id === current)
  const counts = new Map<string, number>()
  const steps = rows.filter((r) => !r.who.endsWith("error"))
  // A file name per edit, so you see what changed without opening the box.
  const files = [...new Set(steps.filter((r) => verb(r)[0] === "edit").map((r) => verb(r)[1].split("/").pop()))]
  for (const r of rows) counts.set(verb(r)[0], (counts.get(verb(r)[0]) ?? 0) + 1)
  const errors = rows.filter(failed).length
  return (
    <details className="work" open={all ?? (here || errors > 0)}>
      <summary>
        <span>{count(steps.length)} step{steps.length === 1 ? "" : "s"}</span>
        <span className="flex flex-wrap gap-1.5">
          {[...counts].filter(([kind]) => kind !== "error").map(([kind, n]) => <span key={kind} className="step-chip">{kind} {count(n)}</span>)}
          {errors > 0 && <span className="step-chip bad">{errors} failed</span>}
          {files.map((f) => <span key={f} className="step-file">{f}</span>)}
        </span>
      </summary>
      {rows.map((r) => (
        <div key={r.id} ref={r.id === current ? mark : undefined} className={r.id === current ? "step-here" : ""}>
          <Step row={r} open={r.id === current || failed(r)} />
        </div>
      ))}
    </details>
  )
}

/** Moves through the whole chat, not only the records loaded around the open one. */
export function Jumps({ chat, current, rows, onPick }: { chat: Chat; current: string; rows: Row[]; onPick: (id: string) => void }) {
  const at = chat.dna.findIndex((m) => m[2] === current)
  const find = (kind: Kind, step: 1 | -1) => {
    for (let i = at < 0 ? (step > 0 ? 0 : chat.dna.length - 1) : at + step; i >= 0 && i < chat.dna.length; i += step) if (chat.dna[i][0] === kind) return chat.dna[i][2]
  }
  const button = (label: string, id: string | undefined) => (
    <button type="button" className="jump" disabled={!id} onClick={() => id && onPick(id)}>{label}</button>
  )
  return (
    <div className="jumps">
      <span className="mono text-[10.5px] flex-1" style={{ color: "var(--ink-mut)" }}>{count(rows.length)} of {count(chat.records)} records</span>
      {button("↑ Prompt", find("u", -1))}
      {button("↓ Prompt", find("u", 1))}
      {button("Next error", find("e", 1))}
    </div>
  )
}

/** The chat as a conversation: your prompts, the answers, and the commands folded between them. */
export function Conversation({ rows, current, mark }: { rows: Row[]; current: string; mark: RefObject<HTMLDivElement | null> }) {
  const [all, setAll] = useState<boolean | null>(null) // null: only errors and the picked record are open
  const groups: Row[][] = []
  for (const r of rows) {
    const last = groups[groups.length - 1]
    if (last && isStep(r) && isStep(last[0])) last.push(r)
    else groups.push([r])
  }
  return (
    <div className="flex flex-col gap-3.5">
      {groups.some((g) => isStep(g[0])) && (
        <button type="button" className="jump self-start" onClick={() => setAll(all !== true)}>{all === true ? "Close all" : "Open all"}</button>
      )}
      {groups.map((g) => {
        const r = g[0]
        if (isStep(r)) return <Work key={`${r.id} ${current} ${all}`} rows={g} current={current} all={all} mark={mark} />
        const mine = r.who === "user"
        return (
          <div key={r.id} ref={r.id === current ? mark : undefined} className={`${mine ? "said-mine" : "said"} ${r.id === current ? "said-here" : ""}`}>
            <div dir="auto" className="said-text" title={r.date}>{mine ? r.text : <Markdown text={r.text} />}</div>
            <div className="mono text-[10px] mt-1" style={{ color: "var(--ink-mut)" }}>{r.who === "user" || r.who === "assistant" ? "" : `${r.who} · `}{r.date}</div>
          </div>
        )
      })}
    </div>
  )
}
