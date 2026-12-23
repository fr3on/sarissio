import { useEffect, useState, type ReactNode } from "react"
import { BaseLogo } from "@/components/BaseLogo"
import { frontMatter } from "@/components/Markdown"
import { k } from "@/lib/format"
import { navigate, to } from "@/lib/router"
import { remote, type Model, type Status } from "@/lib/studio"
import type { Ui } from "@/App"
import { Fetch, useCatalog, type Published } from "./Catalog"

export const gigabytes = (bytes: number) => `${(bytes / 1e9).toFixed(1)} GB`
export const modelName = (m: Model) => m.file.replace(/\.rad$/, "")
export const vision = (m: Model) => m.vision

const modality = (m: Model | Published) => (m.vision ? "Text + Vision" : "Text only")

/** One model. The whole card opens it; its button does only its own thing. */
function Card({ file, title, model, facts, children, compact }: { file: string; title: string; model: Model | Published; facts: [string, ReactNode][]; children: ReactNode; compact?: boolean }) {
  return (
    <div className={`b-all rounded-[10px] ${compact ? "p-3.5" : "p-4.5"} flex flex-col cursor-pointer row-hover min-w-0`} onClick={() => navigate(to("models", file))}>
      <div className="flex items-center gap-3.5">
        <BaseLogo base={model.base} name={title} />
        <div className="min-w-0">
          <a href={to("models", file)} className="block truncate text-[14px] font-semibold" style={{ color: "var(--ink)" }} title={title}>{title}</a>
          <div className="mono truncate text-[11px] mt-0.5" style={{ color: "var(--ink-mut)" }} title={model.base}>{model.base || file}</div>
        </div>
      </div>
      <div className={`flex ${compact ? "gap-x-5 my-3" : "gap-7 my-4"}`}>
        {facts.map(([name, value]) => (
          <div key={name}>
            <div className="text-[11px]" style={{ color: "var(--ink-mut)" }}>{name}</div>
            <div className="mono text-[13px] font-semibold">{value}</div>
          </div>
        ))}
      </div>
      <div className={`mt-auto b-t flex items-center justify-between gap-3 ${compact ? "pt-2.5 min-h-[38px]" : "pt-3"}`}>
        <span onClick={(e) => e.stopPropagation()}>{children}</span>
        <span className="mono truncate text-[11px]" style={{ color: "var(--ink-mut)" }} title={file}>{file}</span>
      </div>
    </div>
  )
}

/** One of the two models that run together. */
function Member({ model, title, role, facts, children }: { model: Model; title: string; role: string; facts: [string, ReactNode][]; children?: ReactNode }) {
  return (
    <div className="flex-1 basis-[320px] min-w-0 p-3.5 flex flex-col cursor-pointer row-hover b-r" onClick={() => navigate(to("models", model.file))}>
      <div className="flex items-center gap-3.5">
        <BaseLogo base={model.base} name={title} />
        <div className="min-w-0 flex-1">
          <a href={to("models", model.file)} className="block truncate text-[14px] font-semibold" style={{ color: "var(--ink)" }} title={title}>{title}</a>
          <div className="mono truncate text-[11px] mt-0.5" style={{ color: "var(--ink-mut)" }} title={model.base}>{model.base || model.file}</div>
        </div>
        <span className="text-[11px] px-2 py-[2px] rounded-full b-all" style={{ color: "var(--ink-sec)" }}>{role}</span>
      </div>
      <div className="flex flex-wrap gap-x-5 gap-y-2 my-3">
        {facts.map(([name, value]) => (
          <div key={name}>
            <div className="text-[11px]" style={{ color: "var(--ink-mut)" }}>{name}</div>
            <div className="mono text-[13px] font-semibold whitespace-nowrap">{value}</div>
          </div>
        ))}
      </div>
      <div className="mt-auto pt-2.5 b-t flex items-center gap-2.5 min-h-[38px]">
        <span className="inline-flex items-center gap-1.5 text-[12px] font-medium" style={{ color: "var(--ok)" }}>
          <span className="dot" style={{ width: 6, height: 6, background: "var(--ok)" }} />Loaded
        </span>
        <span className="mono truncate text-[11px] ml-auto" style={{ color: "var(--ink-mut)" }} title={model.file}>{model.file}</span>
        <span onClick={(e) => e.stopPropagation()}>{children}</span>
      </div>
    </div>
  )
}

/** The context the model itself takes, as its published card states it. */
function useModelContext(repo: string) {
  const [context, setContext] = useState("")
  useEffect(() => {
    if (repo) void remote<{ readme: string }>("hub", { do: "card", repo }).then((r) => r.error || setContext(frontMatter(r.readme).fields.context ?? ""))
  }, [repo])
  return context
}

/** What the server gives each chat, and what the model itself takes when that is more. */
function Served({ repo, set }: { repo: string | undefined; set: string }) {
  const own = useModelContext(repo ?? "")
  return <>{own && own !== set ? `${set} of ${own}` : set}</>
}

function Offered({ m, catalog }: { m: Published; catalog: ReturnType<typeof useCatalog> }) {
  const context = useModelContext(m.repo)
  return (
    <Card file={m.file} title={m.repo.split("/")[1]} model={m} facts={[["Size", gigabytes(m.bytes)], ["Model context", context || "not stated"], ["Modality", modality(m)]]}>
      <Fetch model={m} catalog={catalog} primary />
    </Card>
  )
}

export function Models({ status, ui }: { status: Status; ui: Ui }) {
  const [query, setQuery] = useState("")
  const catalog = useCatalog()
  const found = (text: string, m: { base: string; vision: boolean; reasoning: boolean }) =>
    `${text} ${m.base} ${m.vision ? "vision" : ""} ${m.reasoning ? "reasoning" : ""}`.toLowerCase().includes(query.trim().toLowerCase())
  // A file that is one of the published ones goes by its repository's name, as it did before download.
  const repoOf = (file: string) => catalog.models?.find((m) => m.file === file)?.repo
  const rows = status.models.filter((m) => found(`${repoOf(m.file) ?? ""} ${m.file} local`, m))
  // A published model that is already on the server is its local row.
  const offered = (catalog.models ?? []).filter((m) => !status.models.some((local) => local.file === m.file))
  const published = offered.filter((m) => found(`${m.repo} ${m.file}`, m))
  const used = status.models.reduce((sum, m) => sum + m.bytes, 0)

  const second = status.models.find((m) => m.file === status.settings.second)
  const short = (file: string) => (repoOf(file) ?? file.replace(/\.rad$/, "")).split("/").pop()!

  const first = status.models.find((m) => m.file === status.settings.model)
  // While searching, every match is an ordinary card.
  const pair = !query.trim() && first && second ? { first, second } : null
  const others = pair ? rows.filter((m) => m !== pair.first && m !== pair.second) : rows
  const vram = status.engine?.vram ?? {}
  const gib = (bytes: number) => `${(bytes / 2 ** 30).toFixed(1)} GB`
  const memory = (name: string): [string, ReactNode][] => (vram[name] ? [["In memory", gib(vram[name])]] : [])

  return (
    <div className="flex flex-col min-h-full" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-8 pt-7 pb-5">
        <h1 className="text-[20px] font-semibold tracking-[-0.025em] m-0">Models</h1>
        <div className="mono text-[11.5px] mt-1" style={{ color: "var(--ink-mut)" }}>
          {gigabytes(used)} in models{status.disk && ` · ${gigabytes(status.disk.free)} free on disk`}
          {status.gpu && ` · R9700 (${(status.gpu.total / 2 ** 30).toFixed(1)} GB VRAM)`}
        </div>
      </div>

      <div className="px-8 pb-4 b-b flex items-center justify-between gap-3 flex-wrap">
        <span className="text-[12px]" style={{ color: "var(--ink-mut)" }}>
          {status.models.length} local{!!offered.length && ` · ${offered.length} to download`}
          {second && ` · Mix on: ${short(status.settings.model)} writes, ${second.base.split("/").pop() || short(second.file)} decides`}
        </span>
        <div className="flex items-center gap-2">
          <input type="text" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search models..." className="h-[32px] w-[200px]" />
          <button className="btn btn-sm" onClick={catalog.list} title="Ask huggingface.co/sarissio again">Refresh</button>
        </div>
      </div>

      <div className={pair ? "flex flex-wrap items-stretch gap-x-3.5 gap-y-5 px-8 py-5" : "contents"}>
      {pair && (
        <div className="basis-[680px] grow max-w-[760px] min-w-0 flex flex-col max-md:basis-full">
          <div className="b-all rounded-[10px] overflow-hidden flex-1">
            <div className="flex flex-wrap b-b">
              <Member model={pair.first} title={short(pair.first.file)} role="Writes"
                facts={[["Size", gigabytes(pair.first.bytes)], ...memory("qwen4"), ["Context", <Served key="context" repo={repoOf(pair.first.file)} set={k(status.settings.context)} />], ["Modality", modality(pair.first)]]} />
              <Member model={pair.second} title={pair.second.base.split("/").pop() || short(pair.second.file)} role="Decides"
                facts={[["Size", gigabytes(pair.second.bytes)], ...memory("d1"), ["Context", "4k"], ["Modality", "Text"]]}>
                <button className="btn btn-sm" onClick={() => ui.apply({ second: "" }, `Remove ${short(pair.second.file)} from the mix?`)}>Remove</button>
              </Member>
            </div>
            {status.gpu && vram.qwen4 > 0 && vram.d1 > 0 && (
              <div className="px-3.5 py-2.5" style={{ background: "var(--bg-hover)" }}>
                <div className="h-[6px] rounded-[3px] overflow-hidden flex gap-[2px]" style={{ background: "var(--line)" }}>
                  <div style={{ width: `${(100 * vram.qwen4) / status.gpu.total}%`, background: "var(--ink)" }} />
                  <div style={{ width: `${(100 * vram.d1) / status.gpu.total}%`, background: "var(--accent)" }} />
                </div>
                <div className="mono text-[11px] mt-2" style={{ color: "var(--ink-mut)" }}>
                  {short(pair.first.file)} {gib(vram.qwen4)} · {pair.second.base.split("/").pop()} {gib(vram.d1)} · {(status.gpu.used / 2 ** 30).toFixed(1)} of {gib(status.gpu.total)} used
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      <div className={pair ? "grow basis-[360px] min-w-0 flex flex-col" : "contents"}>
      <div className={`grid gap-3.5 grid-cols-[repeat(auto-fill,minmax(360px,1fr))] max-md:grid-cols-1 ${pair ? "flex-1" : "px-8 py-5"}`}>
        {others.map((m) => (
          <Card
            compact={!!pair}
            key={m.file}
            file={m.file}
            title={(repoOf(m.file) ?? modelName(m)).split("/").pop()!}
            model={m}
            facts={m.task === "decision"
              ? [["Size", gigabytes(m.bytes)], ["Context", "4k"], ["Job", "Decisions"]]
              : [["Size", gigabytes(m.bytes)], ["Context", <Served key="context" repo={repoOf(m.file)} set={k(status.settings.context)} />], ["Modality", modality(m)]]}
          >
            {m.task === "decision" ? (
              m.file === status.settings.second ? (
                <span className="inline-flex items-center gap-3">
                  <span className="inline-flex items-center gap-1.5 text-[12px] font-medium" style={{ color: "var(--ok)" }}>
                    <span className="dot" style={{ width: 6, height: 6, background: "var(--ok)" }} />Mixed with {short(status.settings.model)}
                  </span>
                  <button className="btn btn-sm" onClick={() => ui.apply({ second: "" }, `Remove ${short(m.file)} from the mix?`)}>Remove</button>
                </span>
              ) : (
                <button className="btn btn-sm" onClick={() => ui.apply({ second: m.file }, `Load ${short(m.file)} beside ${short(status.settings.model)}?`)}>Add to mix</button>
              )
            ) : m.file === status.settings.model ? (
              <span className="inline-flex items-center gap-1.5 text-[12px] font-medium" style={{ color: "var(--ok)" }} title="Also the model that starts with the server">
                <span className="dot" style={{ width: 6, height: 6, background: "var(--ok)" }} />Loaded
              </span>
            ) : (
              <button className="btn btn-sm" onClick={() => ui.apply({ model: m.file }, `Load ${m.file}?`)}>Load</button>
            )}
          </Card>
        ))}
        {published.map((m) => (
          <Offered key={`${m.repo}/${m.file}`} m={m} catalog={catalog} />
        ))}
        {!rows.length && !published.length && (
          <div className="col-span-full py-16 text-center" style={{ color: "var(--ink-mut)" }}>No models found.</div>
        )}
      </div>
      </div>
      </div>

      <div className="px-8 py-4 text-[12px]" style={{ color: "var(--ink-mut)" }} role="status">
        {catalog.error ? <span style={{ color: "var(--warn)" }}>{catalog.error}</span>
          : !catalog.models ? "Asking Hugging Face…"
          : <>{catalog.models.length ? "More from " : "Nothing published yet at "}<a href="https://huggingface.co/sarissio" target="_blank" rel="noreferrer" style={{ color: "var(--ink-mut)" }}>huggingface.co/sarissio</a></>}
      </div>
    </div>
  )
}
