import { useEffect, useRef, useState } from "react"
import { Composition, Empty, Label, Seg, Strand } from "@/components/bits"
import { call, folderName, type Hit, type Transcript } from "@/lib/api"
import { nameOf, projectOf, type Chat } from "@/lib/chats"

/** `open` is a record to show: the transcript is read around it. */
export function Search({ chats, open, setOpen }: { chats: Chat[]; open: string; setOpen: (id: string) => void }) {
  const [query, setQuery] = useState("")
  const [status, setStatus] = useState<"all" | "fail" | "clean">("all")
  const [project, setProject] = useState("all")
  const [hits, setHits] = useState<Hit[] | null>(null)
  const [view, setView] = useState<{ id: string; data: Transcript & { error?: string } } | null>(null)
  const mark = useRef<HTMLDivElement>(null)

  const rows = chats.filter((c) => (status === "all" || (status === "fail") === c.errors > 0) && (project === "all" || projectOf(c) === project))
  const id = open || rows[0]?.id || ""
  const chat = chats.find((c) => c.id === id || c.dna.some((m) => m[2] === id))

  useEffect(() => {
    if (query.trim().length < 2) return setHits(null)
    const timer = setTimeout(async () => setHits((await call<{ hits: Hit[] }>("search", { query })).hits ?? []), 300)
    return () => clearTimeout(timer)
  }, [query])

  useEffect(() => {
    let stale = false // an older answer must not replace the chat picked since
    if (id) call<Transcript>("read", { id }).then((data) => !stale && setView({ id, data }))
    return () => void (stale = true)
  }, [id])
  // Braces matter: an effect must not return what scrollIntoView returns.
  useEffect(() => {
    mark.current?.scrollIntoView({ block: "nearest" })
  }, [view])

  return (
    <div className="search-split">
      <aside className="b-r flex flex-col min-h-0" style={{ background: "var(--bg-subtle)" }}>
        <div className="p-3.5 b-b flex flex-col gap-2.5">
          <input type="text" dir="auto" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search sessions, projects, text..." aria-label="Search chats" className="w-full" />
          <div className="flex items-center gap-2">
            <Seg value={status} onChange={setStatus} options={[["all", "All"], ["fail", "Fail"], ["clean", "Clean"]]} />
            <select value={project} onChange={(e) => setProject(e.target.value)} className="h-[28px] mono text-[10.5px] py-0 min-w-0 flex-1" aria-label="Project">
              <option value="all">All projects</option>
              {[...new Set(chats.map(projectOf))].sort().map((p) => <option key={p}>{p}</option>)}
            </select>
          </div>
        </div>
        <div className="flex-1 overflow-auto divide-y divide-[var(--line)]">
          {hits
            ? hits.filter((h) => project === "all" || folderName(h.folder) === project).map((h) => (
                <div key={h.id} className={`p-3.5 row-hover ${id === h.id ? "row-selected" : ""}`} onClick={() => setOpen(h.id)}>
                  <div dir="auto" className="text-[12.5px] font-medium leading-snug">{h.title || "Untitled chat"}</div>
                  <div className="mono text-[10.5px] mt-1" style={{ color: "var(--ink-mut)" }}>{h.id.startsWith("cc:") ? "" : "opencode · "}{folderName(h.folder)} · {h.who}</div>
                  <div dir="auto" className="text-[12px] mt-1 line-clamp-3 break-words" style={{ color: "var(--ink-sec)" }}>{h.text}</div>
                </div>
              ))
            : rows.map((c) => (
                <div key={c.id} className={`p-3.5 row-hover ${chat?.id === c.id ? "row-selected" : ""}`} onClick={() => setOpen(c.id)}>
                  <div className="flex items-start justify-between gap-2">
                    <span dir="auto" className="text-[12.5px] font-medium leading-snug line-clamp-2">{nameOf(c)}</span>
                    {c.errors > 0 && <span className="dot mt-1.5" style={{ background: "var(--err)" }} title="Had a failure" />}
                  </div>
                  <div className="mono text-[10.5px] mt-1 flex justify-between gap-2" style={{ color: "var(--ink-mut)" }}>
                    <span className="truncate">{projectOf(c)}</span>
                    <span>{c.records} records</span>
                  </div>
                  <div className="mt-2 flex justify-between items-center gap-2 overflow-hidden">
                    <div className="min-w-0 overflow-hidden"><Strand chat={c} height={18} width={3} /></div>
                    <span className="mono text-[10px] shrink-0" style={{ color: "var(--ink-mut)" }}>{c.source}</span>
                  </div>
                </div>
              ))}
          {hits && !hits.length && <Empty title="Nothing found" />}
        </div>
      </aside>

      <section className="overflow-auto px-8 py-7 min-w-0">
        {!view?.data.rows ? <Empty title={view?.data.error ?? "No chat selected"}>Import or start a chat to see it here.</Empty> : (
          <div className="max-w-[740px]">
            <div className="b-b pb-5 mb-6">
              <h1 dir="auto" className="text-[18px] font-semibold tracking-[-0.02em] m-0">{view.data.title || "Untitled chat"}</h1>
              {chat && (
                <>
                  <div className="mono text-[11px] mt-1.5 flex items-center gap-3 flex-wrap" style={{ color: "var(--ink-mut)" }}>
                    <span title={chat.project}>{projectOf(chat)}</span><span>·</span><span>{chat.date}</span><span>·</span><span>{chat.records} records</span><span>·</span><span>{chat.source}</span>
                  </div>
                  <div className="mt-5 p-4 rounded-[8px] b-all" style={{ background: "var(--bg-subtle)" }}>
                    <div className="flex items-center justify-between gap-2 mb-3 flex-wrap">
                      <Label>Session DNA · click any strand to jump</Label>
                      <Composition chat={chat} />
                    </div>
                    <div className="overflow-x-auto pb-1"><Strand chat={chat} height={42} width={6} onPick={setOpen} /></div>
                  </div>
                </>
              )}
            </div>
            <div className="flex flex-col gap-5">
              {view.data.rows.map((r) => (
                <div key={r.id} ref={r.id === view.id ? mark : undefined} className={r.id === view.id && view.id !== chat?.id ? "turn-highlight" : ""}>
                  <div className="flex items-center justify-between mb-1">
                    <span className="text-[11px] font-semibold uppercase tracking-[0.05em]" style={{ color: /error/.test(r.who) ? "var(--err)" : /assistant/.test(r.who) ? "var(--accent)" : /tool/.test(r.who) ? "var(--ok)" : "var(--ink)" }}>{r.who}</span>
                    <span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{r.date}</span>
                  </div>
                  <div dir="auto" className={`whitespace-pre-wrap break-words leading-relaxed ${/tool|error/.test(r.who) ? "mono text-[12px]" : "text-[13.5px]"}`}>{r.text}</div>
                </div>
              ))}
            </div>
          </div>
        )}
      </section>
    </div>
  )
}
