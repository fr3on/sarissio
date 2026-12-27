import "./knowledge.css"
import { useEffect, useRef, useState, type ReactNode } from "react"
import { count } from "@/lib/format"
import type { Ui } from "@/App"

export type Fact = {
  id: number
  group: string
  text: string
  state: "pending" | "kept"
  pinned: boolean
  tier: "core" | "mcp"
  replaces: string
  chat: string
  chat_title: string
  date: string
}
/** What a fact was before a change, as the server gives it back. */
export type Before = { id: number; state: string; tier: string; pinned: boolean }

const GROUPS: [string, string][] = [["what", "What it is"], ["decisions", "Decisions"], ["gotchas", "Gotchas"], ["where", "Where things are"], ["run", "How to run"], ["open", "Still open"]]
const LABEL = new Map(GROUPS)
const SIZES = [25, 50, 100]
/** A rough size past which the start of every chat is getting heavy. */
const GUIDE = 4000

/** Text with `code` between backticks. */
const rich = (text: string): ReactNode => text.split(/`([^`]+)`/g).map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part))

type Props = {
  facts: Fact[]
  /** The exact text every new chat is given. */
  sent: string
  share: boolean
  general: boolean
  ui: Ui
  /** Makes one change and reads the facts again; null when it failed. */
  change: (body: object) => Promise<Before[] | null>
  /** Counts up each time the waiting facts are asked for. */
  review?: number
}

/** Everything known about a project: found, filtered and decided one at a time or all together. */
export function Knowledge({ facts, sent, share, general, ui, change, review }: Props) {
  const [tab, setTab] = useState<"kept" | "pending" | "">("")
  const section = useRef<HTMLElement>(null)
  // "Review them" above opens what waits, here.
  useEffect(() => {
    if (!review) return
    setTab("pending")
    section.current?.scrollIntoView({ behavior: "smooth" })
  }, [review])
  const [group, setGroup] = useState("")
  const [kind, setKind] = useState("")
  const [chat, setChat] = useState<string | null>(null)
  const [query, setQuery] = useState("")
  const [view, setView] = useState("list")
  const [sort, setSort] = useState("new")
  const [size, setSize] = useState(50)
  const [page, setPage] = useState(0)
  const [cursor, setCursor] = useState(0)
  const [picked, setPicked] = useState(new Set<number>())
  const [open, setOpen] = useState(new Set<number>())
  const [editing, setEditing] = useState<number | null>(null)
  const [undo, setUndo] = useState<Before[] | null>(null)
  const [busy, setBusy] = useState(false)
  const search = useRef<HTMLInputElement>(null)

  const kept = facts.filter((f) => f.state === "kept")
  const waiting = facts.filter((f) => f.state === "pending")
  const always = kept.filter((f) => f.tier === "core").length
  // Until a tab is chosen, what waits for a yes comes first.
  const at = tab || (waiting.length ? "pending" : "kept")
  const base = at === "kept" ? kept : waiting

  const words = query.trim().toLowerCase()
  const is = (f: Fact) => (kind === "core" ? f.tier === "core" : kind === "mcp" ? f.tier === "mcp" : kind === "pinned" ? f.pinned : kind === "new" ? !f.replaces : kind === "changes" ? !!f.replaces : true)
  const matching = base.filter((f) => (!group || f.group === group) && is(f) && (chat === null || f.chat === chat) && (!words || `${f.text} ${f.chat_title}`.toLowerCase().includes(words)))
  matching.sort((a, b) => (sort === "long" ? b.text.length - a.text.length : (sort === "new" ? -1 : 1) * (a.date.localeCompare(b.date) || a.id - b.id)))
  if (view === "chat") {
    const order = new Map<string, number>()
    for (const f of matching) if (!order.has(f.chat)) order.set(f.chat, order.size)
    matching.sort((a, b) => order.get(a.chat)! - order.get(b.chat)!)
  }
  const chats = new Map<string, { title: string; ids: number[] }>()
  for (const f of base) {
    const held = chats.get(f.chat)
    if (held) held.ids.push(f.id)
    else chats.set(f.chat, { title: f.chat_title || "Untitled chat", ids: [f.id] })
  }
  const top = [...chats].sort((a, b) => b[1].ids.length - a[1].ids.length).slice(0, 8)

  const pages = Math.max(1, Math.ceil(matching.length / size))
  const current = Math.min(page, pages - 1)
  const shown = matching.slice(current * size, (current + 1) * size)
  const line = Math.min(cursor, Math.max(0, shown.length - 1))

  /** Another filter is another list: what was picked in the old one is let go. */
  const filter = (apply: () => void) => {
    apply()
    setPage(0)
    setCursor(0)
    setPicked(new Set())
  }

  async function run(body: object, takeBack = true) {
    setBusy(true)
    const before = await change(body)
    setBusy(false)
    if (before) {
      setUndo(takeBack && before.length ? before : null)
      setPicked(new Set())
    }
  }

  /** A change to several facts, asked about first when it reaches past what is on screen. */
  function many(verb: "keep" | "dismiss" | "core" | "demand", ids: number[], extra: object = {}) {
    const go = () => run({ do: verb, ids, ...extra })
    const unseen = ids.filter((id) => !shown.some((f) => f.id === id)).length
    const sends = verb === "core" || (verb === "keep" && "tier" in extra && extra.tier === "core")
    if (!unseen && !(sends && ids.length > 10)) return void go()
    const word = { keep: "Keep", dismiss: verbName(), core: "Send at the start", demand: "Only when asked for" }[verb]
    ui.confirm({
      title: `${word}: ${count(ids.length)} facts?`,
      text: sends ? "Every new chat in this project will be given all of them." : `${count(unseen)} of them are not on this page.`,
      yes: word,
      run: go,
    })
  }
  const verbName = () => (at === "kept" ? "Remove" : "Dismiss")

  const toggle = (set: Set<number>, id: number) => {
    const next = new Set(set)
    if (!next.delete(id)) next.add(id)
    return next
  }

  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement
      if (e.metaKey || e.ctrlKey || e.altKey || busy) return
      if (target.closest("input, textarea, select, button, a, [role=dialog], [role=alertdialog]") || document.querySelector("[role=dialog], [role=alertdialog]")) return
      if (e.key === "/") return (e.preventDefault(), search.current?.focus())
      const f = shown[line]
      if (!f) return
      if (e.key === "j") setCursor(Math.min(shown.length - 1, line + 1))
      else if (e.key === "k") setCursor(Math.max(0, line - 1))
      else if (e.key === "x") setPicked(toggle(picked, f.id))
      else if (e.key === "Enter") setOpen(toggle(open, f.id))
      else if (e.key === "y" && at === "pending") void run({ do: "keep", tier: "mcp", ids: [f.id] })
      else if (e.key === "n" && at === "pending") void run({ do: "dismiss", ids: [f.id] })
      else return
      e.preventDefault()
      requestAnimationFrame(() => document.querySelector(".kb-row.cur")?.scrollIntoView({ block: "nearest" }))
    }
    window.addEventListener("keydown", press)
    return () => window.removeEventListener("keydown", press)
  })

  // Nothing is given out while sharing is off, so the bar stays empty.
  const tokens = share && !general ? Math.round(sent.length / 4) : 0
  const choice = (value: string, now: string, set: (v: string) => void, label: string, n: number) => (
    <button key={value || "all"} type="button" className={now === value ? "on" : ""} aria-pressed={now === value} onClick={() => filter(() => set(now === value ? "" : value))}>
      <span>{label}</span><span>{count(n)}</span>
    </button>
  )
  const n = (test: (f: Fact) => boolean) => base.filter(test).length

  if (!facts.length) return (
    <section>
      <div className="sec-head"><h2 className="sec-title">What agents know</h2></div>
      <p className="kb-empty">Nothing kept yet. “Read new chats” asks the model on your server what is worth remembering.</p>
    </section>
  )

  return (
    <section className="kb" ref={section}>
      <div className="sec-head"><h2 className="sec-title">What agents know</h2><span className="note">Agents only receive facts after you keep them.</span></div>

      <div className="kb-meter">
        <div><span>Kept</span><b>{count(kept.length)}</b></div>
        <div><span>Sent at the start</span><b>{count(always)}</b></div>
        <div><span>Only when asked for</span><b>{count(kept.length - always)}</b></div>
        <div><span>Waiting for you</span><b>{count(waiting.length)}</b></div>
        <div className="wide">
          <div className="kb-size">
            <span>{general ? "Nothing is sent for chats without a project folder." : !share ? "Sharing is off, so new chats are given nothing." : <>Every new chat starts with <strong>about {count(tokens)} tokens</strong> of facts.</>}</span>
            <span style={{ color: tokens > GUIDE ? "var(--warn)" : undefined }}>{tokens > GUIDE ? `Past ${count(GUIDE)}: move some to “when asked”` : `guide: ${count(GUIDE)}`}</span>
          </div>
          <div className="kb-bar"><i style={{ width: `${Math.min(100, (100 * tokens) / GUIDE)}%`, background: tokens > GUIDE ? "var(--warn)" : undefined }} /></div>
        </div>
      </div>

      <div className="kb-tabs" role="tablist">
        {([["kept", "Kept", kept.length], ["pending", "To review", waiting.length]] as const).map(([id, label, total]) => (
          <button key={id} type="button" role="tab" aria-selected={at === id} className={at === id ? "on" : ""} onClick={() => filter(() => (setTab(id), setGroup(""), setKind(""), setChat(null)))}>{label} <span>{count(total)}</span></button>
        ))}
      </div>

      <div className="kb-layout">
        <aside className="kb-side">
          <h4>Kind</h4>
          {choice("", group, setGroup, "All", base.length)}
          {GROUPS.map(([id, label]) => choice(id, group, setGroup, label, n((f) => f.group === id)))}
          <h4>{at === "kept" ? "When agents see it" : "Type"}</h4>
          {at === "kept"
            ? [choice("core", kind, setKind, "At the start", n((f) => f.tier === "core")), choice("mcp", kind, setKind, "When asked for", n((f) => f.tier === "mcp")), choice("pinned", kind, setKind, "Pinned", n((f) => f.pinned))]
            : [choice("new", kind, setKind, "New facts", n((f) => !f.replaces)), choice("changes", kind, setKind, "Changes a fact", n((f) => !!f.replaces))]}
          <h4>From chat</h4>
          {top.map(([id, c]) => (
            <button key={id || "none"} type="button" className={chat === id ? "on" : ""} aria-pressed={chat === id} title={c.title} onClick={() => filter(() => setChat(chat === id ? null : id))}><span>{c.title}</span><span>{count(c.ids.length)}</span></button>
          ))}
        </aside>

        <div style={{ minWidth: 0 }}>
          <div className="kb-tools">
            <input ref={search} type="search" value={query} placeholder="Search facts, files, commands…  ( / )" aria-label="Search facts" onChange={(e) => filter(() => setQuery(e.target.value))} />
            <select value={view} aria-label="Layout" onChange={(e) => filter(() => setView(e.target.value))}><option value="list">One list</option><option value="chat">Grouped by chat</option></select>
            <select value={sort} aria-label="Order" onChange={(e) => filter(() => setSort(e.target.value))}><option value="new">Newest first</option><option value="old">Oldest first</option><option value="long">Longest first</option></select>
            <select value={size} aria-label="Per page" onChange={(e) => filter(() => setSize(Number(e.target.value)))}>{SIZES.map((s) => <option key={s} value={s}>{s} a page</option>)}</select>
          </div>

          <div className="kb-list" aria-busy={busy}>
            {!shown.length && <div className="kb-empty">{base.length ? "Nothing matches. Clear the search or a filter." : at === "pending" ? "Nothing waits for you." : "Nothing kept yet."}</div>}
            {shown.map((f, i) => {
              const head = view === "chat" && (i === 0 || shown[i - 1].chat !== f.chat)
              const all = head ? matching.filter((m) => m.chat === f.chat).map((m) => m.id) : []
              const isOpen = open.has(f.id) || editing === f.id
              return (
                <div key={f.id}>
                  {head && (
                    <div className="kb-chat">
                      <strong>{f.chat_title || "Untitled chat"}</strong><span>{count(all.length)} facts</span><span className="grow" />
                      {at === "pending" ? (
                        <>
                          <button type="button" className="btn btn-sm" disabled={busy} onClick={() => many("keep", all, { tier: "mcp" })}>Keep this chat</button>
                          <button type="button" className="btn btn-sm" disabled={busy} onClick={() => many("dismiss", all)}>Dismiss this chat</button>
                        </>
                      ) : <button type="button" className="btn btn-sm" disabled={busy} onClick={() => many("demand", all)}>All only when asked</button>}
                    </div>
                  )}
                  <div className={`kb-row ${picked.has(f.id) ? "sel" : ""} ${isOpen ? "open" : ""} ${i === line ? "cur" : ""}`} onClick={() => (setCursor(i), setOpen(toggle(open, f.id)))}>
                    <input type="checkbox" checked={picked.has(f.id)} aria-label="Select" onClick={(e) => e.stopPropagation()} onChange={() => setPicked(toggle(picked, f.id))} />
                    <span className="g">{LABEL.get(f.group)}</span>
                    {editing === f.id ? (
                      <input className="fact-input" autoFocus defaultValue={f.text} onClick={(e) => e.stopPropagation()} onBlur={() => setEditing(null)}
                        onKeyDown={async (e) => {
                          if (e.key === "Escape") setEditing(null)
                          if (e.key === "Enter") { await run({ do: "edit", id: f.id, text: e.currentTarget.value }, false); setEditing(null) }
                        }} />
                    ) : <span className="t">{rich(f.text)}</span>}
                    <span className={`tag ${at === "pending" ? (f.replaces ? "upd" : "new") : f.tier === "core" ? "core" : ""}`}>{at === "pending" ? (f.replaces ? "changes" : "new") : f.pinned ? "pinned" : f.tier === "core" ? "at start" : "when asked"}</span>
                    <span className="d">{f.date.slice(0, 10)}</span>
                    {isOpen && (
                      <div className="more" onClick={(e) => e.stopPropagation()}>
                        {f.replaces && <div className="was">Replaces: <s>{f.replaces}</s></div>}
                        <span>{f.chat ? <>From <button type="button" className="chat-link" onClick={() => ui.openChat(f.chat)}>{f.chat_title || "Untitled chat"}</button></> : "Chat no longer here"}</span>
                        <span className="grow" />
                        {at === "pending" ? (
                          <>
                            <button type="button" className="btn btn-sm btn-primary" disabled={busy} onClick={() => run({ do: "keep", tier: "mcp", ids: [f.id] })}>Keep</button>
                            <button type="button" className="btn btn-sm" disabled={busy} onClick={() => run({ do: "keep", tier: "core", ids: [f.id] })}>Keep and send at start</button>
                            <button type="button" className="btn btn-sm" disabled={busy} onClick={() => run({ do: "dismiss", ids: [f.id] })}>Dismiss</button>
                          </>
                        ) : (
                          <>
                            <button type="button" className="btn btn-sm" disabled={busy} onClick={() => run({ do: f.tier === "core" ? "demand" : "core", ids: [f.id] })}>{f.tier === "core" ? "Only when asked" : "Send at start"}</button>
                            <button type="button" className="btn btn-sm" disabled={busy} onClick={() => run({ do: "pin", id: f.id })}>{f.pinned ? "Unpin" : "Pin"}</button>
                            <button type="button" className="btn btn-sm" onClick={() => setEditing(f.id)}>Edit</button>
                            <button type="button" className="btn btn-sm" disabled={busy} onClick={() => ui.confirm({ title: "Remove this fact?", text: f.text, yes: "Remove", run: () => run({ do: "remove", ids: [f.id] }) })}>Remove</button>
                          </>
                        )}
                      </div>
                    )}
                  </div>
                </div>
              )
            })}
          </div>

          <div className="kb-foot">
            <span>
              <label><input type="checkbox" checked={!!shown.length && shown.every((f) => picked.has(f.id))} onChange={(e) => setPicked(e.target.checked ? new Set([...picked, ...shown.map((f) => f.id)]) : new Set())} /> this page</label>
              {" · "}{matching.length ? current * size + 1 : 0}–{Math.min(matching.length, (current + 1) * size)} of {count(matching.length)}
              <span className="keys"> · <kbd>j</kbd><kbd>k</kbd> move <kbd>x</kbd> select {at === "pending" && <><kbd>y</kbd> keep <kbd>n</kbd> dismiss </>}<kbd>↵</kbd> open</span>
            </span>
            <span className="pages">
              {undo && <button type="button" className="btn btn-sm" disabled={busy} onClick={() => run({ do: "restore", rows: [...undo].reverse() }, false)}>Undo</button>}
              <button type="button" className="btn btn-sm" disabled={!current} onClick={() => setPage(0)}>First</button>
              <button type="button" className="btn btn-sm" disabled={!current} onClick={() => setPage(current - 1)}>Previous</button>
              Page {current + 1} / {pages}
              <button type="button" className="btn btn-sm" disabled={current >= pages - 1} onClick={() => setPage(current + 1)}>Next</button>
              <button type="button" className="btn btn-sm" disabled={current >= pages - 1} onClick={() => setPage(pages - 1)}>Last</button>
            </span>
          </div>
        </div>
      </div>

      {!!picked.size && (
        <div className="kb-bulk">
          <strong>{count(picked.size)} selected</strong>
          {picked.size < matching.length && <button type="button" className="btn btn-sm" onClick={() => setPicked(new Set(matching.map((f) => f.id)))}>Select all {count(matching.length)} matching</button>}
          {at === "pending" ? (
            <>
              <button type="button" className="btn btn-sm btn-primary" disabled={busy} onClick={() => many("keep", [...picked], { tier: "mcp" })}>Keep</button>
              <button type="button" className="btn btn-sm" disabled={busy} onClick={() => many("keep", [...picked], { tier: "core" })}>Keep and send at start</button>
              <button type="button" className="btn btn-sm" disabled={busy} onClick={() => many("dismiss", [...picked])}>Dismiss</button>
            </>
          ) : (
            <>
              <button type="button" className="btn btn-sm btn-primary" disabled={busy} onClick={() => many("demand", [...picked])}>Only when asked</button>
              <button type="button" className="btn btn-sm" disabled={busy} onClick={() => many("core", [...picked])}>Send at start</button>
              <button type="button" className="btn btn-sm" disabled={busy} onClick={() => ui.confirm({ title: `Remove ${count(picked.size)} facts?`, text: "Agents will no longer be told them.", yes: "Remove", run: () => run({ do: "remove", ids: [...picked] }) })}>Remove</button>
            </>
          )}
          <button type="button" className="btn btn-sm" onClick={() => setPicked(new Set())}>Clear</button>
        </div>
      )}
    </section>
  )
}
