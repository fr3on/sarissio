import "./chat.css"
import { useEffect, useRef, useState } from "react"
import { Empty } from "@/components/bits"
import { Markdown } from "@/components/Markdown"
import { Conversation, failed } from "@/components/Transcript"
import { call, type Row, type Transcript } from "@/lib/api"
import { chatOf, GENERAL, nameOf, projectOf, type Chat } from "@/lib/chats"
import { count } from "@/lib/format"
import { navigate, to } from "@/lib/router"

/** One thing asked: its record, and how many steps and failures followed it. */
type Ask = { id: string; chat: Chat; steps: number; failed: number }
const SIZE = 60
/** The most records of one exchange the server sends. */
const MOST = 400

/** A chat read from its timeline. One without a prompt is a single entry. */
function asksOf(chat: Chat): Ask[] {
  const found: Ask[] = []
  let before = ""
  for (const [kind, , id] of chat.dna) {
    // A long prompt is stored as several records in a row: they are one ask.
    if ((kind === "u" && before !== "u") || !found.length) found.push({ id, chat, steps: 0, failed: 0 })
    const last = found[found.length - 1]
    if (kind === "t" || kind === "c") last.steps++
    if (kind === "e") last.failed++
    before = kind
  }
  return found
}

/** The exchange a record is part of; the latest one when the address names none. */
function pick(asks: Ask[], chats: Chat[], at: string): string {
  if (asks.some((a) => a.id === at)) return at
  const chat = chatOf(chats, at)
  if (!chat) return asks[0]?.id ?? ""
  const where = chat.dna.findIndex((m) => m[2] === at)
  for (let i = where; i >= 0; i--) if (chat.dna[i][0] === "u" && chat.dna[i - 1]?.[0] !== "u") return chat.dna[i][2]
  return chat.dna[0]?.[2] ?? ""
}

const plain = (text: string) => text.replace(/\s+/g, " ").trim()

/** A project's chats as one list of what was asked, and one answer to read. */
export function ProjectChat({ name, chats, at }: { name: string; chats: Chat[]; at: string }) {
  const [texts, setTexts] = useState<Record<string, Row>>({})
  const [shown, setShown] = useState(SIZE)
  const [query, setQuery] = useState("")
  const [hits, setHits] = useState<string[] | null>(null)
  const [turn, setTurn] = useState<{ id: string; rows?: Row[]; error?: string } | null>(null)
  const main = useRef<HTMLElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const mark = useRef<HTMLDivElement>(null)

  const mine = chats.filter((c) => projectOf(c) === name)
  // Newest first: the chats as they are listed, and each one from its end.
  const asks = mine.flatMap((c) => asksOf(c).reverse())
  const id = pick(asks, mine, at)
  const rows = hits ? asks.filter((a) => hits.includes(a.id)) : asks
  const index = rows.findIndex((a) => a.id === id)
  const visible = rows.slice(0, Math.max(shown, index + 1))
  const ask = asks.find((a) => a.id === id)

  const missing = visible.filter((a) => !texts[a.id]).map((a) => a.id).slice(0, 200).join(" ")
  useEffect(() => {
    if (!missing) return
    call<{ rows: Row[] }>("asks", { ids: missing.split(" ") }).then((r) => r.rows && setTexts((old) => ({ ...old, ...Object.fromEntries(r.rows.map((row) => [row.id, row])) })))
  }, [missing])

  // The count changes while the chat is still being written, so it is read again.
  const records = ask?.chat.records
  useEffect(() => {
    let stale = false // an older answer must not replace the one picked since
    if (id) call<Transcript & { error?: string }>("turn", { id }).then((data) => !stale && setTurn({ id, rows: data.rows, error: data.error }))
    return () => void (stale = true)
  }, [id, records])

  useEffect(() => {
    main.current?.scrollTo(0, 0)
    list.current?.querySelector("[aria-current=true]")?.scrollIntoView({ block: "nearest" })
  }, [id])

  // Part of the folder path the search looks in first; quick chats have no common one.
  const folder = name === GENERAL ? "" : `/${name}`
  useEffect(() => {
    if (query.trim().length < 2) return setHits(null)
    let stale = false
    const timer = setTimeout(async () => {
      const found = (await call<{ hits: { id: string }[] }>("search", { query, project: folder })).hits ?? []
      // A hit can be an answer or a step: show the prompt it came from. A long record has pieces.
      if (!stale) setHits(found.map((h) => h.id.replace(/\.\d+$/, ".0")).filter((h) => chatOf(mine, h)).map((h) => pick(asks, mine, h)))
    }, 300)
    return () => void ((stale = true), clearTimeout(timer))
  }, [query, folder])

  const open = (next?: Ask) => next && navigate(to("project", name, next.id))
  const found = turn?.id === id ? turn : null
  const all = found?.rows ?? []
  // The prompt is the run of records it starts with, the answer the last run the model wrote.
  const said = (r: Row | undefined, who: string) => !!r && r.who.endsWith(who)
  let start = 0
  while (said(all[start], "user")) start++
  let end = all.length
  while (end > start && !said(all[end - 1], "assistant")) end--
  let from = end
  while (from > start && said(all[from - 1], "assistant")) from--
  const prompt = all.slice(0, start).map((r) => r.text).join("\n\n")
  const answer = all.slice(from, end).map((r) => r.text).join("\n\n")
  const work = all.filter((_, i) => i >= start && (i < from || i >= end))
  const broke = work.filter(failed).length
  const moves = (e: React.KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key]
    if (!step || index < 0 || !rows[index + step]) return
    e.preventDefault()
    open(rows[index + step])
  }

  return (
    <div className="search-split ask-split">
      <aside className="b-r flex flex-col min-h-0" style={{ background: "var(--bg-subtle)" }}>
        <div className="ask-head">
          <a href={to("project", name)}>← {name}</a>
          <input type="text" dir="auto" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search this project" aria-label="Search this project" className="w-full" />
        </div>
        <div className="ask-list" ref={list} onKeyDown={moves}>
          {visible.map((a, i) => (
            <div key={a.id}>
              {a.chat !== visible[i - 1]?.chat && (
                <div className="ask-group"><b dir="auto">{nameOf(a.chat)}</b><span>{a.chat.date.slice(0, 10)} · {a.chat.source}</span></div>
              )}
              <button type="button" className="ask" aria-current={a.id === id} onClick={() => open(a)}>
                <span dir="auto">{plain(texts[a.id]?.text ?? "…")}</span>
                {a.steps + a.failed > 0 && <small className={a.failed ? "bad" : ""}>{count(a.steps)} step{a.steps === 1 ? "" : "s"}{a.failed ? `, ${count(a.failed)} failed` : ""}</small>}
              </button>
            </div>
          ))}
          {rows.length > visible.length && <button type="button" className="jump m-3" onClick={() => setShown(visible.length + SIZE)}>Show older</button>}
          {!rows.length && <Empty title={hits ? "Nothing found" : "No chats yet"} />}
        </div>
      </aside>

      <section className="overflow-auto min-w-0" ref={main}>
        {!ask ? <Empty title="Loading chats…" /> : !found ? null : found.error ? <Empty title={found.error} /> : (
          <article className="ask-page">
            <div className="ask-meta">{nameOf(ask.chat)} · {all[0]?.date} · {ask.chat.source}</div>
            {prompt && <h1 dir="auto" className={prompt.length > 200 ? "long" : ""}>{prompt}</h1>}
            {answer ? <div dir="auto" className="ask-answer"><Markdown text={answer} /></div> : <p className="ask-meta">No written answer.</p>}
            {!!work.length && (
              <details className="ask-did" key={id}>
                <summary>What it ran{broke ? <span className="bad"> · {count(broke)} failed</span> : ""}</summary>
                {all.length >= MOST && <p className="ask-meta">A very long one: the middle is not shown.</p>}
                <Conversation rows={work} current="" mark={mark} />
              </details>
            )}
            <div className="ask-move">
              <button type="button" onClick={() => open(rows[index + 1])} disabled={index < 0 || !rows[index + 1]}>← Earlier</button>
              <button type="button" onClick={() => open(rows[index - 1])} disabled={index <= 0}>Later →</button>
            </div>
          </article>
        )}
      </section>
    </div>
  )
}
