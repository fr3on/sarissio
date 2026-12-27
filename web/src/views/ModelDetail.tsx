import { scheme } from "@/lib/scheme"
import { ChevronLeft } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"
import { Architecture } from "@/components/Architecture"
import { Seg } from "@/components/bits"
import { Markdown, frontMatter } from "@/components/Markdown"
import { ModelTags } from "@/components/ModelTags"
import { SERVED, snippet, type Snippet } from "@/lib/agents"
import { k } from "@/lib/format"
import { navigate, to } from "@/lib/router"
import { AMD_ONLY, remote, type Status } from "@/lib/studio"
import type { Ui } from "@/App"
import { Fetch, useCatalog } from "./Catalog"
import { FitNote, NvidiaFetch, gigabytes, modelName, useNvidia, vision, type Nvidia } from "./Models"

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

/** Other makers' cards carry raw HTML, badges and pictures from other sites, which cannot be shown here. */
const readable = (text: string) =>
  text.replace(/<!--[\s\S]*?-->/g, "").replace(/\[!\[[^\]]*\]\([^)]*\)\]\([^)]*\)/g, "").replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/<\/?[a-zA-Z][^>\n]*>/g, "").replace(/^>\s*\[!\w+\]\s*$/gm, "").replace(/\n{3,}/g, "\n\n")

function Card({ card }: { card: ReturnType<typeof useCard> }) {
  return card.readme ? <Markdown text={readable(frontMatter(card.readme).body)} /> : (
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

/** A listed NVIDIA model that is not on the server: what it is, its saved card, and how to get it. */
function Listed({ m, status, back }: { m: Nvidia; status: Status; back: ReactNode }) {
  const catalog = useCatalog()
  const card = useCard(m.repo)
  const url = `https://huggingface.co/${m.repo}`
  const [owner, name] = m.repo.split("/")
  const { fields } = frontMatter(card.readme ?? "")
  const free = status.disk?.free
  const facts: [string, ReactNode][] = [
    ["Download", gigabytes(m.bytes)],
    ["Model context", m.context ? k(m.context) : "not stated"],
    ["Modality", m.vision ? "Text + Vision" : "Text only"],
    ["Licence", fields.license ?? "see the card"],
  ]
  return (
    <div className="flex flex-col min-h-full" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-6 md:px-8 pt-6 pb-6 b-b">
        {back}
        <div className="flex items-start justify-between gap-4 flex-wrap">
          <div className="min-w-0">
            <div className="mono text-[11.5px]" style={{ color: "var(--ink-mut)" }}>{owner} · NVIDIA · SGLang</div>
            <div className="flex items-center gap-2.5 flex-wrap">
              <h1 className="text-[22px] font-semibold tracking-[-0.025em] m-0 break-all">{name}</h1>
              <span className="inline-flex items-center px-2 py-0.5 rounded-full text-[11.5px] font-medium" style={{ color: "var(--ink-sec)", background: "var(--bg-hover)" }}>{m.installed ? "On disk" : "Not downloaded"}</span>
            </div>
            <ModelTags model={m} />
            {m.fit && <div className="mt-2 text-[11.5px]" style={{ color: "var(--ink-mut)" }}><FitNote fit={m.fit} />{m.fit.why}</div>}
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            <a href={url} target="_blank" rel="noreferrer" className="btn">Open on Hugging Face</a>
            {status.sglang || status.nvidia_only ? <NvidiaFetch m={m} catalog={catalog} primary /> : <span className="text-[12px]" style={{ color: "var(--ink-mut)" }}>Needs an NVIDIA card</span>}
          </div>
        </div>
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
            <Title>On this server</Title>
            <Facts rows={[["Size", gigabytes(m.bytes)], ["Free on disk", free === undefined ? "unknown" : gigabytes(free)]]} />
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

const BOX = "rounded-[8px] p-3 min-w-0"
const SURFACE = { background: "var(--bg-canvas)", border: "1px solid var(--line)" }

/** A log line as its time and what it says, without the host and process in front. */
function event(line: string) {
  const found = /(\d\d:\d\d:\d\d)\b.*?\]: (?:[IWE] )?(.*)/.exec(line)
  return found ? [found[1], found[2]] : ["", line]
}

export function ModelDetail({ file, status, ui }: { file: string; status: Status; ui: Ui }) {
  const [tab, setTab] = useState<Snippet>("openai")
  const [events, setEvents] = useState<string[] | null>(null)
  const m = status.models.find((x) => x.file === file)
  const decides = m?.task === "decision"
  const loaded = m?.file === (decides ? status.settings.second : status.settings.model)
  const catalog = useCatalog()
  const published = catalog.models?.find((x) => x.file === file)
  const nvidia = useNvidia()
  const listed = nvidia.models?.find((x) => x.repo.split("/")[1] === file)
  const repo = published?.repo ?? listed?.repo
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
  if (!m && listed) return <Listed m={listed} status={status} back={back} />
  if (!m && !file.endsWith(".rad") && !nvidia.models && !nvidia.error) return <div className="px-8 pt-6">{back}<div className="text-[13px]" role="status">Asking Hugging Face…</div></div>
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
    ? `curl ${scheme(status)}://${status.address}/v1/systemone \\\n  -H "Content-Type: application/json" \\\n  -d '{"model": "d1", "state": "A coding agent wants to run: git status", "questions": {"safe": {"type": "noul", "instructions": "Is this safe to run without asking?"}}}'`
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
                {!status.sglang && <button className="btn btn-danger" onClick={remove}>Remove</button>}
                {decides
                  ? <button className="btn btn-primary" onClick={() => ui.apply({ second: m.file }, `Add ${m.file} to the mix?`)}>Add to mix</button>
                  : <button className="btn btn-primary" onClick={() => (status.nvidia_only && !status.sglang ? ui.toast(AMD_ONLY) : ui.apply({ model: m.file }, `Load ${m.file}?`))}>Load on server</button>}
              </>
            )}
          </div>
        </div>
      </div>

      <div className="flex-1 grid grid-cols-1 xl:grid-cols-12">
        {/* Wide: what the model's card says. A file with no published card has its usage here instead. */}
        <div className="xl:col-span-8 min-w-0 b-r order-2 xl:order-1 px-6 md:px-8 py-6">
          {repo ? <section aria-label="Model card"><Card card={card} /></section> : usage}
          {m.arch && <div className="mt-6"><Architecture arch={m.arch} served={settings.context} guess={loaded ? settings.guess : undefined} /></div>}
        </div>

        {/* Narrow: how to connect, then what this server says about the file. The rest is folded. */}
        <aside className="xl:col-span-4 px-4 md:px-5 py-5 min-w-0 flex flex-col gap-3 order-1 xl:order-2" style={{ background: "var(--bg-subtle)" }}>
          <div className={BOX} style={SURFACE}>
            <div className="flex items-center justify-between gap-2">
              <span className="mono text-[12px] break-all">{status.address}/v1</span>
              <button className="btn btn-sm shrink-0" onClick={() => ui.copy(`${scheme(status)}://${status.address}/v1`, "Copied address")}>Copy URL</button>
            </div>
            {repo && <div className="mt-3">{usage}</div>}
          </div>

          <div className="grid grid-cols-3 gap-2">
            {(decides
              ? [["Context", "4k"], ["Questions", "4"], ["Served as", "d1"]]
              : [["Context", k(settings.context)], ["Token pool", loaded && pool ? k(pool) : "–"], ["Per slot", loaded && pool ? k(pool / settings.seqs) : "–"]]
            ).map(([label, value]) => (
              <div key={label} className={BOX} style={SURFACE}>
                <div className="text-[11px]" style={{ color: "var(--ink-mut)" }}>{label}</div>
                <div className="mono text-[15px] font-semibold mt-0.5">{value}</div>
              </div>
            ))}
          </div>

          <div className={BOX} style={SURFACE}>
            <div className="flex items-center justify-between gap-2">
              <span className="text-[12px] font-semibold">GPU memory</span>
              {loaded && (decides ? held : gpu) ? (
                <span className="mono text-[12px]">{decides ? `${((held ?? 0) / 2 ** 30).toFixed(1)} GB` : `${(gpu!.used / 2 ** 30).toFixed(1)} / ${(gpu!.total / 2 ** 30).toFixed(1)} GB`}</span>
              ) : null}
            </div>
            {loaded && gpu && !decides && (
              <div className="h-[8px] w-full rounded-[4px] overflow-hidden flex mt-2" style={{ background: "var(--bg-hover)" }} role="img" aria-label="GPU memory in use">
                <div style={{ width: `${(100 * gpu.used) / gpu.total}%`, background: "var(--accent)" }} />
              </div>
            )}
            <div className="text-[11px] mt-1.5" style={{ color: "var(--ink-mut)" }}>
              {!loaded ? "Measured after the model is loaded." : decides ? "Held by the decision model." : `The engine reserves it all · ${settings.headroom} MiB left free`}
            </div>
          </div>

          <details className={BOX} style={SURFACE}>
            <summary className="text-[12px] font-semibold cursor-pointer">Details</summary>
            <p className="text-[12px] mt-2 mb-0 leading-relaxed" style={{ color: "var(--ink-sec)" }}>
              Converted to the engine's own format from {from || "a checkpoint"}.
              {decides ? " Answers yes or no, choice and score questions; it does not chat." : vision(m) ? " Includes the vision weights, so agents can send screenshots." : " Text only."}
            </p>
            <Facts rows={[["Served as", decides ? "d1" : SERVED], ["Modality", vision(m) ? "Text + Vision" : "Text only"], ["File", m.file], ["Size", gigabytes(m.bytes)], ["Changed", m.modified ? new Date(m.modified * 1000).toLocaleString() : "unknown"]]} />
          </details>

          <details className={BOX} style={SURFACE}>
            <summary className="text-[12px] font-semibold cursor-pointer">
              Recent events
              <span className="font-normal ml-2 text-[11px]" style={{ color: "var(--ink-mut)" }}>
                {!loaded ? "for the loaded model" : events?.length ? event(events[0]).join(" · ") : events ? "nothing recent" : "loading…"}
              </span>
            </summary>
            {events?.map((line, i) => {
              const [at, said] = event(line)
              return (
                <div key={i} className="flex gap-2 py-1.5 mono text-[11px] b-t mt-1.5" style={{ color: "var(--ink-sec)" }}>
                  <span className="shrink-0" style={{ color: "var(--ink-mut)" }}>{at}</span>
                  <span className="min-w-0 break-words">{said}</span>
                </div>
              )
            })}
            <a href="/logs/engine" className="inline-block mt-2 text-[11.5px]" style={{ color: "var(--ink-sec)" }}>View logs</a>
          </details>
        </aside>
      </div>
    </div>
  )
}
