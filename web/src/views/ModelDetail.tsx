import { ChevronLeft } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"
import { Seg } from "@/components/bits"
import { Markdown, frontMatter } from "@/components/Markdown"
import { ModelTags } from "@/components/ModelTags"
import { SERVED, snippet, type Snippet } from "@/lib/agents"
import { k } from "@/lib/format"
import { navigate, to } from "@/lib/router"
import { remote, type Status } from "@/lib/studio"
import type { Ui } from "@/App"
import { Fetch, useCatalog } from "./Catalog"
import { gigabytes, modelName, vision } from "./Models"

const TABS: [Snippet, string][] = [["openai", "OpenAI"], ["opencode", "opencode"], ["anthropic", "Anthropic"], ["claude", "Claude Code"]]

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
  const [tab, setTab] = useState<Snippet>("openai")
  const [events, setEvents] = useState<string[] | null>(null)
  const m = status.models.find((x) => x.file === file)
  const decides = m?.task === "decision"
  const loaded = m?.file === (decides ? status.settings.second : status.settings.model)
  const [limits, setLimits] = useState<{ context?: number; seqs?: number }>({})
  useEffect(() => setLimits({}), [file])
  const context = limits.context ?? status.settings.context
  const seqs = limits.seqs ?? status.settings.seqs
  const changes = {
    ...(context !== status.settings.context && { context }),
    ...(seqs !== status.settings.seqs && { seqs }),
  }
  const catalog = useCatalog()
  const published = catalog.models?.find((x) => x.file === file)
  const repo = published?.repo
  const card = useCard(repo)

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
  const remove = () =>
    ui.confirm({
      title: `Remove ${repo ?? modelName(m)}?`,
      text: `This deletes ${m.file} (${gigabytes(m.bytes)}) from the server for good. ` +
        (repo ? "You can download it again from Hugging Face." : "It is not among the published models, so it cannot be downloaded again from here."),
      yes: "Remove",
      run: async () => {
        const r = await remote<{ error?: string }>("hub", { do: "remove", file: m.file })
        if (r.error) return ui.toast(r.error)
        ui.toast(`Removed ${m.file}`)
        navigate(to("models"))
      },
    })
  const pool = engine?.kv_tokens_total ?? 0
  // A decision model is asked questions, not chatted with.
  const code = decides
    ? `curl http://${status.address}/v1/systemone \\\n  -H "Content-Type: application/json" \\\n  -d '{"model": "d1", "state": "A coding agent wants to run: git status", "questions": {"safe": {"type": "noul", "instructions": "Is this safe to run without asking?"}}}'`
    : snippet(tab, status)
  const held = engine?.vram?.d1
  const from = m.from || published?.base
  const usage = (
    <div className="min-w-0">
      <div className="flex items-center justify-between gap-2">
        <Title>Usage</Title>
        <button className="btn btn-sm h-[28px]" onClick={() => ui.copy(code, "Copied snippet")}>Copy snippet</button>
      </div>
      {!decides && <div className="mt-2 overflow-x-auto"><Seg value={tab} onChange={setTab} options={TABS} /></div>}
      <pre className="m-0 mt-2 p-3 rounded-[6px] b-all mono text-[11px] leading-[1.6] overflow-x-auto" style={{ background: "var(--bg-canvas)" }}>{code}</pre>
    </div>
  )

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
                {loaded ? (decides ? "In the mix, starts with the server" : "Loaded, starts with the server") : "On disk"}
              </span>
            </div>
            <ModelTags model={m} />
            <div className="mt-1.5 mono text-[11.5px] break-all" style={{ color: "var(--ink-mut)" }}>{m.file}</div>
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            <button className="btn" onClick={() => ui.copy(m.file, "Copied file name")}>Copy file name</button>
            {loaded ? (
              <>
                {decides && <button className="btn" onClick={() => ui.apply({ second: "" }, `Remove ${m.file} from the mix?`)}>Remove from mix</button>}
                <button className="btn" onClick={() => ui.restart()}>Restart engine</button>
              </>
            ) : (
              <>
                <button className="btn btn-danger" onClick={remove}>Remove</button>
                {decides
                  ? <button className="btn btn-primary" onClick={() => ui.apply({ second: m.file }, `Add ${m.file} to the mix?`)}>Add to mix</button>
                  : <button className="btn btn-primary" onClick={() => ui.apply({ model: m.file, ...changes }, `Load ${m.file}?`)}>Load on server</button>}
              </>
            )}
          </div>
        </div>
      </div>

      {/* One engine serves one model, so these are the server's limits, set where a model is loaded. */}
      {!decides && (
      <div className="px-6 md:px-8 py-4 b-b flex items-center gap-x-8 gap-y-3 flex-wrap text-[12px]">
        <div className="flex items-center gap-3" title="Largest window one agent can use.">
          <span style={{ color: "var(--ink-mut)" }}>Context size</span>
          <Seg value={context} onChange={(context) => setLimits({ ...limits, context })} options={[[65536, "64k"], [131072, "128k"], [262144, "256k"], [524288, "512k"]]} />
        </div>
        <label className="flex items-center gap-3" title="Parallel slots (1 to 16); more wait in line.">
          <span style={{ color: "var(--ink-mut)" }}>Agents at once</span>
          <input type="range" min={1} max={16} value={seqs} onChange={(e) => setLimits({ ...limits, seqs: Number(e.target.value) })} className="w-[160px]" />
          <span className="mono font-medium w-[22px] text-right">{seqs}</span>
        </label>
        {Object.keys(changes).length > 0 && (
          loaded
            ? <button className="btn btn-primary btn-sm" onClick={() => ui.apply(changes, "Apply and restart the engine?", () => setLimits({}))}>Apply & Restart</button>
            : <span style={{ color: "var(--ink-mut)" }}>Applied when you load this model.</span>
        )}
      </div>
      )}

      <div className="flex-1 grid grid-cols-1 xl:grid-cols-12">
        {/* Wide: what the model's card says. A file with no published card has its usage here instead. */}
        <div className="xl:col-span-8 min-w-0 b-r order-2 xl:order-1 px-6 md:px-8 py-6">
          {repo ? <section aria-label="Model card"><Card card={card} /></section> : usage}
        </div>

        {/* Narrow: the facts about this file on this server. */}
        <aside className="xl:col-span-4 px-6 md:px-8 py-6 min-w-0 flex flex-col gap-7 order-1 xl:order-2" style={{ background: "var(--bg-subtle)" }}>
          {repo && usage}
          <div>
            <Title>Overview</Title>
            <p className="text-[12.5px] mt-2 mb-0 leading-relaxed" style={{ color: "var(--ink-sec)" }}>
              Converted to the engine's own format from {from || "a checkpoint"}.
              {decides ? " Answers yes or no, choice and score questions; it does not chat." : vision(m) ? " Includes the vision weights, so agents can send screenshots." : " Text only."}
            </p>
            <Facts rows={[["Context window", decides ? "4k" : k(settings.context)], ["Modality", vision(m) ? "Text + Vision" : "Text only"], ["Served as", decides ? "d1" : SERVED]]} />
          </div>
          <div>
            <Title>Memory &amp; GPU</Title>
            {decides && loaded ? (
              <Facts rows={[["Graphics memory", held ? `${(held / 2 ** 30).toFixed(1)} GB` : "no reading"], ["Questions at once", "4"]]} />
            ) : !loaded || !gpu ? (
              <p className="text-[12.5px] mt-3 mb-0" style={{ color: "var(--ink-mut)" }}>Measured after the model is loaded.</p>
            ) : (
              <>
                <div className="h-[10px] w-full rounded-[4px] overflow-hidden flex mt-3" style={{ background: "var(--bg-hover)" }} role="img" aria-label="GPU memory in use">
                  <div style={{ width: `${(100 * gpu.used) / gpu.total}%`, background: "var(--accent)" }} />
                </div>
                <div className="mono text-[11px] mt-2.5" style={{ color: "var(--ink-sec)" }}>
                  {(gpu.used / 2 ** 30).toFixed(1)} of {(gpu.total / 2 ** 30).toFixed(1)} GB in use · the engine reserves it all
                </div>
                <Facts rows={[["Token pool", pool ? `${k(pool)} tokens` : "no reading"], ["Pool per slot", pool ? `${k(pool / settings.seqs)} tokens` : "no reading"]]} />
              </>
            )}
          </div>
          <div>
            <Title>Server settings</Title>
            <Facts rows={[["Memory left free", `${status.settings.headroom} MiB`], ["Address", status.address]]} />
          </div>
          <div>
            <Title>File</Title>
            <Facts rows={[["Name", m.file], ["Size", gigabytes(m.bytes)], ["Changed", m.modified ? new Date(m.modified * 1000).toLocaleString() : "unknown"]]} />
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
