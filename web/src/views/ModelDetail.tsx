import { ChevronLeft } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"
import { Seg } from "@/components/bits"
import { Markdown, frontMatter } from "@/components/Markdown"
import { ModelTags } from "@/components/ModelTags"
import { SERVED, snippet, type Snippet } from "@/lib/agents"
import { k } from "@/lib/format"
import { remote, type Status } from "@/lib/studio"
import type { Ui } from "@/App"
import { Fetch, useCatalog } from "./Catalog"
import { gigabytes, modelName, vision } from "./Models"

const TABS: [Snippet, string][] = [["opencode", "opencode"], ["openai", "OpenAI"], ["anthropic", "Anthropic"], ["claude", "Claude Code"]]

function Title({ children }: { children: ReactNode }) {
  return <h2 className="text-[11px] font-medium uppercase tracking-[0.06em] m-0" style={{ color: "var(--ink-mut)" }}>{children}</h2>
}

function Facts({ rows }: { rows: [string, ReactNode][] }) {
  return (
    <div className="divide-y text-[12px] mt-2">
      {rows.map(([name, value]) => (
        <div key={name} className="flex items-start justify-between gap-3 py-2.5">
          <span style={{ color: "var(--ink-mut)" }}>{name}</span>
          <span className="mono text-right break-all">{value}</span>
        </div>
      ))}
    </div>
  )
}

/** The card of a published repository, once there is one to ask for. */
function useCard(repo?: string) {
  const [card, setCard] = useState<{ readme?: string; error?: string }>({})
  useEffect(() => {
    setCard({})
    if (repo) remote<{ readme: string }>("hub", { do: "card", repo }).then(setCard)
  }, [repo])
  return card
}

function Card({ card }: { card: ReturnType<typeof useCard> }) {
  return card.readme ? <Markdown text={frontMatter(card.readme).body} /> : (
    <div className="text-[12.5px]" style={{ color: "var(--ink-mut)" }} role="status">{card.error ?? "Reading the model card…"}</div>
  )
}

/** A published model that is not on the server yet: what it is, its card, and the way to get it. */
function Offered({ file, status, back }: { file: string; status: Status; back: ReactNode }) {
  const catalog = useCatalog()
  const m = catalog.models?.find((x) => x.file === file)
  const card = useCard(m?.repo)

  if (!m)
    return (
      <div className="px-8 pt-6">
        {back}
        <div className="text-[13px]" role="status">
          {catalog.error || (!catalog.models ? "Asking Hugging Face…" : <>There is no model file called <span className="mono">{file}</span>, here or published.</>)}
        </div>
      </div>
    )

  const url = `https://huggingface.co/${m.repo}`
  const [owner, name] = m.repo.split("/")
  const { fields } = frontMatter(card.readme ?? "")
  const free = status.disk?.free
  const facts: [string, ReactNode][] = [
    ["Download", gigabytes(m.bytes)],
    ["Model context", fields.context ?? "not stated"],
    ["Modality", m.vision ? "Text + Vision" : "Text only"],
    ["Licence", fields.license ?? "see the card"],
  ]
  return (
    <div className="flex flex-col min-h-full" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-6 md:px-8 pt-6 pb-6 b-b">
        {back}
        <div className="flex items-start justify-between gap-4 flex-wrap">
          <div className="min-w-0">
            <div className="mono text-[11.5px]" style={{ color: "var(--ink-mut)" }}>{owner}</div>
            <div className="flex items-center gap-2.5 flex-wrap">
              <h1 className="text-[22px] font-semibold tracking-[-0.025em] m-0 break-all">{name}</h1>
              <span className="inline-flex items-center px-2 py-0.5 rounded-full text-[11.5px] font-medium" style={{ color: "var(--ink-sec)", background: "var(--bg-hover)" }}>Not downloaded</span>
            </div>
            {fields.summary && <p className="text-[13.5px] mt-1.5 mb-0 max-w-[72ch]" style={{ color: "var(--ink-sec)" }}>{fields.summary}</p>}
            <ModelTags model={m} />
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            <a href={url} target="_blank" rel="noreferrer" className="btn">Open on Hugging Face</a>
            <Fetch model={m} catalog={catalog} primary />
          </div>
        </div>
        {catalog.error && <div className="mt-2 text-[12px]" style={{ color: "var(--warn)" }} role="status">{catalog.error}</div>}
        <div className="grid grid-cols-2 sm:grid-cols-4 mt-5 pt-5 b-t gap-y-4 gap-x-6">
          {facts.map(([label, value]) => (
            <div key={label}>
              <div className="text-[11px]" style={{ color: "var(--ink-mut)" }}>{label}</div>
              <div className="mono text-[15px] font-semibold mt-0.5">{value}</div>
            </div>
          ))}
        </div>
      </div>

      <div className="flex-1 grid grid-cols-1 xl:grid-cols-12">
        <section className="xl:col-span-8 min-w-0 b-r px-6 md:px-8 py-6" aria-label="Model card">
          <Card card={card} />
        </section>
        <aside className="xl:col-span-4 px-6 md:px-8 py-6 min-w-0 flex flex-col gap-7" style={{ background: "var(--bg-subtle)" }}>
          <div>
            <Title>File</Title>
            <Facts rows={[["Name", m.file], ["Size", gigabytes(m.bytes)], ["Free on disk", free === undefined ? "unknown" : gigabytes(free)]]} />
          </div>
          <div>
            <Title>Source</Title>
            <Facts rows={[["Converted from", m.base || "unknown"], ["Repository", <a href={url} target="_blank" rel="noreferrer">{m.repo}</a>]]} />
          </div>
        </aside>
      </div>
    </div>
  )
}

export function ModelDetail({ file, status, ui }: { file: string; status: Status; ui: Ui }) {
  const [tab, setTab] = useState<Snippet>("opencode")
  const [events, setEvents] = useState<string[] | null>(null)
  const m = status.models.find((x) => x.file === file)
  const loaded = m?.file === status.settings.model
  const catalog = useCatalog()
  const published = catalog.models?.find((x) => x.file === file)
  const repo = published?.repo
  const card = useCard(repo)
  const [view, setView] = useState<"server" | "card">("server")

  // The engine's log names models by their served name, so only the loaded file has lines.
  useEffect(() => {
    setEvents(null)
    if (loaded)
      remote<{ lines: string[] }>("logs", { service: "engine" }).then((r) =>
        setEvents((r.lines ?? []).filter((l) => / model \w+/.test(l) && !l.includes("req ")).slice(-5).reverse()),
      )
  }, [file, loaded])

  const back = (
    <a href="/models" className="inline-flex items-center gap-1.5 text-[12px] font-medium mb-3" style={{ color: "var(--ink-mut)" }}>
      <ChevronLeft size={13} />Back to Models
    </a>
  )
  if (!m) return <Offered file={file} status={status} back={back} />

  const { gpu, engine, settings } = status
  const pool = engine?.kv_tokens_total ?? 0
  const code = snippet(tab, status)
  const from = m.from || published?.base
  const showCard = view === "card" && !!repo

  return (
    <div className="flex flex-col min-h-full" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-6 md:px-8 pt-6 pb-5 b-b">
        {back}
        <div className="flex items-start justify-between gap-4 flex-wrap">
          <div className="min-w-0">
            <div className="flex items-center gap-2.5 flex-wrap">
              <h1 className="text-[22px] font-semibold tracking-[-0.025em] m-0 break-all">{repo ?? modelName(m)}</h1>
              <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11.5px] font-medium"
                style={loaded ? { color: "var(--ok)", background: "var(--ok-soft)" } : { color: "var(--ink-sec)", background: "var(--bg-hover)" }}>
                {loaded && <span className="dot" style={{ width: 6, height: 6, background: "var(--ok)" }} />}
                {loaded ? "Loaded" : "On disk"}
              </span>
            </div>
            <ModelTags model={m} />
            <div className="mt-1.5 mono text-[11.5px] break-all" style={{ color: "var(--ink-mut)" }}>{m.path}</div>
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            <button className="btn" onClick={() => ui.copy(m.path, "Copied file path")}>Copy path</button>
            {loaded ? (
              <>
                <button className="btn" onClick={() => ui.restart()}>Restart engine</button>
                <a href="/settings" className="btn">Settings</a>
              </>
            ) : (
              <button className="btn btn-primary" onClick={() => ui.apply({ model: m.file }, `Load ${m.file}?`)}>Load on server</button>
            )}
          </div>
        </div>
      </div>

      <div className="flex-1 grid grid-cols-1 xl:grid-cols-12">
        <div className="xl:col-span-8 min-w-0 b-r">
          {repo && (
            <div className="px-6 md:px-8 pt-4">
              <Seg value={view} onChange={setView} options={[["server", "On this server"], ["card", "Model card"]]} />
            </div>
          )}
          {showCard ? <section className="px-6 md:px-8 py-6" aria-label="Model card"><Card card={card} /></section> : <>
          <section className="px-6 md:px-8 py-6 b-b">
            <Title>Overview</Title>
            <p className="text-[13.5px] mt-2 leading-relaxed max-w-[72ch]" style={{ color: "var(--ink-sec)" }}>
              Converted to the engine's own format from {from || "a checkpoint"}.
              {vision(m) ? " Includes the vision weights, so agents can send screenshots." : " Text only."}
            </p>
            <div className="grid grid-cols-2 sm:grid-cols-4 mt-5 pt-5 b-t gap-y-4 gap-x-6">
              {([["Converted from", from || "unknown"], ["Context window", k(settings.context)], ["Modality", vision(m) ? "Text + Vision" : "Text only"], ["Served as", SERVED]] as const).map(([name, value]) => (
                <div key={name}>
                  <div className="text-[11px]" style={{ color: "var(--ink-mut)" }}>{name}</div>
                  <div className="mono text-[14px] font-semibold mt-0.5">{value}</div>
                </div>
              ))}
            </div>
          </section>

          <section className="px-6 md:px-8 py-6 b-b">
            <Title>Memory &amp; GPU</Title>
            {!loaded || !gpu ? (
              <p className="text-[12.5px] mt-3 mb-0" style={{ color: "var(--ink-mut)" }}>Measured after the model is loaded.</p>
            ) : (
              <>
                <div className="h-[10px] w-full rounded-[4px] overflow-hidden flex mt-3" style={{ background: "var(--bg-hover)" }} role="img" aria-label="GPU memory in use">
                  <div style={{ width: `${(100 * gpu.used) / gpu.total}%`, background: "var(--accent)" }} />
                </div>
                <div className="mono text-[11px] mt-2.5" style={{ color: "var(--ink-sec)" }}>
                  {(gpu.used / 2 ** 30).toFixed(1)} of {(gpu.total / 2 ** 30).toFixed(1)} GB in use · the engine reserves it all
                </div>
                <Facts rows={[
                  ["Token pool", pool ? `${k(pool)} tokens` : "no reading"],
                  ["Agent slots", settings.seqs],
                  ["Pool per slot", pool ? `${k(pool / settings.seqs)} tokens` : "no reading"],
                  ["Left free", `${settings.headroom} MiB`],
                ]} />
              </>
            )}
          </section>

          <section className="px-6 md:px-8 py-6">
            <div className="flex items-center justify-between gap-3 flex-wrap mb-3">
              <div className="flex items-center gap-3 flex-wrap">
                <Title>Usage</Title>
                <Seg value={tab} onChange={setTab} options={TABS} />
              </div>
              <button className="btn btn-sm h-[28px]" onClick={() => ui.copy(code, "Copied snippet")}>Copy snippet</button>
            </div>
            <pre className="m-0 p-4 rounded-[6px] b-all mono text-[11.5px] leading-[1.65] overflow-x-auto" style={{ background: "var(--bg-subtle)" }}>{code}</pre>
          </section>
          </>}
        </div>

        <aside className="xl:col-span-4 px-6 md:px-8 py-6 min-w-0 flex flex-col gap-7" style={{ background: "var(--bg-subtle)" }}>
          <div>
            <Title>File</Title>
            <Facts rows={[["Name", m.file], ["Size", gigabytes(m.bytes)], ["Changed", m.modified ? new Date(m.modified * 1000).toLocaleString() : "unknown"]]} />
          </div>
          <div>
            <div className="flex items-center justify-between gap-2">
              <Title>Server settings</Title>
              <a href="/settings" className="text-[11.5px]" style={{ color: "var(--ink-sec)" }}>Edit</a>
            </div>
            <Facts rows={[["Context limit", `${k(settings.context)} tokens`], ["Agents at once", settings.seqs], ["Memory left free", `${settings.headroom} MiB`], ["Address", status.address]]} />
          </div>
          <div>
            <div className="flex items-center justify-between gap-2">
              <Title>Recent events</Title>
              <a href="/logs/engine" className="text-[11.5px]" style={{ color: "var(--ink-sec)" }}>View logs</a>
            </div>
            {events?.length ? (
              <div className="divide-y mono text-[11px] mt-2">{events.map((line, i) => <div key={i} className="py-2 break-words" style={{ color: "var(--ink-sec)" }}>{line}</div>)}</div>
            ) : (
              <div className="py-3 text-[12px]" style={{ color: "var(--ink-mut)" }}>{!loaded ? "Shown for the loaded model." : events ? "Nothing about loading in the recent log." : "Loading…"}</div>
            )}
          </div>
        </aside>
      </div>
    </div>
  )
}
