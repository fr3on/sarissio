import "./sent-preview.css"
import { useEffect, useState, type ReactNode } from "react"
import { count } from "@/lib/format"
import type { Ui } from "@/App"
import type { Fact as Kept } from "@/views/Knowledge"

type Part = { head: string; facts: string[] }

/** The text agents receive, taken apart for reading. It is shown as it is under "Raw". */
function parse(sent: string) {
  const parts: Part[] = []
  const notes: string[] = []
  for (const line of sent.split("\n")) {
    const part = parts[parts.length - 1]
    if (/^(What it is|Decisions|Gotchas|Where things are|How to run|Still open):$/.test(line)) parts.push({ head: line.slice(0, -1), facts: [] })
    else if (/^\d+ more facts are kept/.test(line)) notes.push(line)
    else if (part && line.startsWith("- ")) part.facts.push(line.slice(2))
    else if (part && line) part.facts[part.facts.length - 1] += `\n${line}`
    else if (line) notes.unshift(line)
  }
  return { parts, notes }
}

const HEADS: [string, string][] = [["what", "What it is"], ["decisions", "Decisions"], ["gotchas", "Gotchas"], ["where", "Where things are"], ["run", "How to run"], ["open", "Still open"]]

/** The kept facts as Markdown, those sent at the start and those given when asked alike. */
function markdown(project: string, facts: Kept[]) {
  const parts = HEADS.map(([group, head]) => {
    const lines = facts.filter((f) => f.state === "kept" && f.group === group).map((f) => `- ${f.text.replace(/\n/g, "\n  ")}`)
    return lines.length ? `## ${head}\n\n${lines.join("\n")}\n` : ""
  })
  return [`# ${project}\n`, ...parts.filter(Boolean)].join("\n")
}

function save(name: string, text: string, type: string) {
  const link = document.createElement("a")
  link.href = URL.createObjectURL(new Blob([text], { type }))
  link.download = name
  link.click()
  setTimeout(() => URL.revokeObjectURL(link.href), 1000)
}

/** A fact with its `code` set apart and the searched words marked. */
function Fact({ text, find }: { text: string; find: string }) {
  const marked = (words: string): ReactNode => {
    if (!find) return words
    const at = words.toLowerCase().indexOf(find)
    return at < 0 ? words : <>{words.slice(0, at)}<mark>{words.slice(at, at + find.length)}</mark>{marked(words.slice(at + find.length))}</>
  }
  return <li dir="auto">{text.split(/`([^`]+)`/).map((piece, i) => (i % 2 ? <code key={i} dir="ltr">{marked(piece)}</code> : <span key={i}>{marked(piece)}</span>))}</li>
}

export function SentPreview({ project, facts, sent, share, ui, close, review }: { project: string; facts: Kept[]; sent: string; share: boolean; ui: Ui; close: () => void; review: () => void }) {
  const [raw, setRaw] = useState(false)
  const [query, setQuery] = useState("")
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && close()
    addEventListener("keydown", key)
    return () => removeEventListener("keydown", key)
  }, [close])

  const { parts, notes } = parse(sent)
  const total = parts.reduce((n, p) => n + p.facts.length, 0)
  const find = query.trim().toLowerCase()
  const shown = parts.map((p) => ({ ...p, facts: p.facts.filter((f) => f.toLowerCase().includes(find)) })).filter((p) => p.facts.length)

  const kept = facts.filter((f) => f.state === "kept").length
  const waiting = facts.filter((f) => f.state === "pending").length
  const file = project.replace(/[^\p{L}\p{N}._-]+/gu, "-") || "project"
  const exports = [
    { label: "What agents receive", kind: ".md", off: !sent, run: () => save(`${file}-sent.md`, sent, "text/markdown") },
    { label: `All kept facts (${count(kept)})`, kind: ".md", off: !kept, run: () => save(`${file}-facts.md`, markdown(project, facts), "text/markdown") },
    { label: `Every fact, kept or waiting (${count(facts.length)})`, kind: ".json", off: !facts.length, run: () => save(`${file}-facts.json`, JSON.stringify(facts, null, 2), "application/json") },
  ]

  return (
    <div className="backdrop" onClick={close}>
      <div className="modal sp" role="dialog" aria-modal="true" aria-label="What agents receive" onClick={(e) => e.stopPropagation()}>
        <div className="modal-head">
          <div>
            <strong>What agents receive</strong>
            <div className="sp-sub">{!share ? "Sharing is off, so nothing is sent now." : sent ? `At the start of each new chat: ${count(total)} facts, about ${count(Math.round(sent.length / 4))} tokens` : "No facts are sent at the start yet."}</div>
          </div>
          <div className="sp-actions">
            <button className="btn btn-sm" disabled={!sent} onClick={() => ui.copy(sent, "Copied the text")}>Copy</button>
            <details className="sp-export">
              <summary className="btn btn-sm">Export ▾</summary>
              <div>
                {exports.map((e) => <button key={e.label} disabled={e.off} onClick={(event) => (e.run(), event.currentTarget.closest("details")?.removeAttribute("open"))}>{e.label}<span>{e.kind}</span></button>)}
              </div>
            </details>
            <button className="btn btn-sm" autoFocus onClick={close}>Close</button>
          </div>
        </div>
        {sent && (
          <div className="sp-bar">
            <div className="sp-tabs" role="group" aria-label="View">
              <button aria-pressed={!raw} onClick={() => setRaw(false)}>Readable</button>
              <button aria-pressed={raw} onClick={() => setRaw(true)}>Raw text</button>
            </div>
            {!raw && <input type="search" placeholder="Find in these facts" aria-label="Find in these facts" value={query} onChange={(e) => setQuery(e.target.value)} />}
          </div>
        )}
        {sent && !raw && (
          <div className="sp-jump">
            {shown.map((p) => <button key={p.head} onClick={() => document.getElementById(`sp-${p.head}`)?.scrollIntoView({ block: "start", behavior: "smooth" })}>{p.head}<span>{p.facts.length}</span></button>)}
          </div>
        )}
        <div className="modal-body">
          {!sent ? (
            <div className="sp-empty">
              <strong>Nothing to show yet</strong>
              <p>{waiting ? `Agents only receive facts you keep. ${count(waiting)} ${waiting === 1 ? "fact is" : "facts are"} waiting for your review.` : kept ? "The kept facts are only given when an agent asks for them." : "Read new chats first, then keep the facts agents should get."}</p>
              {!!waiting && <button className="btn btn-primary" onClick={review}>Review them</button>}
            </div>
          ) : raw ? <pre>{sent}</pre> : (
            <>
              {!find && notes.map((n) => <p key={n} className="sp-note">{n}</p>)}
              {shown.map((p) => (
                <section key={p.head} id={`sp-${p.head}`}>
                  <h4>{p.head}<span>{p.facts.length}</span></h4>
                  <ul>{p.facts.map((f, i) => <Fact key={i} text={f} find={find} />)}</ul>
                </section>
              ))}
              {find && !shown.length && <p className="sp-note">Nothing here matches “{query}”.</p>}
            </>
          )}
        </div>
      </div>
    </div>
  )
}
