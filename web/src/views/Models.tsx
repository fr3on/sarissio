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
function Card({ file, title, model, facts, children }: { file: string; title: string; model: Model | Published; facts: [string, ReactNode][]; children: ReactNode }) {
  return (
    <div className="b-all rounded-[10px] p-4.5 flex flex-col cursor-pointer row-hover min-w-0" onClick={() => navigate(to("models", file))}>
      <div className="flex items-center gap-3.5">
        <BaseLogo base={model.base} name={title} />
        <div className="min-w-0">
          <a href={to("models", file)} className="block truncate text-[14px] font-semibold" style={{ color: "var(--ink)" }} title={title}>{title}</a>
          <div className="mono truncate text-[11px] mt-0.5" style={{ color: "var(--ink-mut)" }} title={model.base}>{model.base || file}</div>
        </div>
      </div>
      <div className="flex gap-7 my-4">
        {facts.map(([name, value]) => (
          <div key={name}>
            <div className="text-[11px]" style={{ color: "var(--ink-mut)" }}>{name}</div>
            <div className="mono text-[13px] font-semibold">{value}</div>
          </div>
        ))}
      </div>
      <div className="mt-auto pt-3 b-t flex items-center justify-between gap-3">
        <span onClick={(e) => e.stopPropagation()}>{children}</span>
        <span className="mono truncate text-[11px]" style={{ color: "var(--ink-mut)" }} title={file}>{file}</span>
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
        </span>
        <div className="flex items-center gap-2">
          <input type="text" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search models..." className="h-[32px] w-[200px]" />
          <button className="btn btn-sm" onClick={catalog.list} title="Ask huggingface.co/sarissio again">Refresh</button>
        </div>
      </div>

      <div className="px-8 py-5 grid gap-3.5 grid-cols-[repeat(auto-fill,minmax(360px,1fr))] max-md:grid-cols-1">
        {rows.map((m) => (
          <Card
            key={m.file}
            file={m.file}
            title={(repoOf(m.file) ?? modelName(m)).split("/").pop()!}
            model={m}
            facts={[["Size", gigabytes(m.bytes)], ["Context", <Served key="context" repo={repoOf(m.file)} set={k(status.settings.context)} />], ["Modality", modality(m)]]}
          >
            {m.file === status.settings.model ? (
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

      <div className="px-8 py-4 text-[12px]" style={{ color: "var(--ink-mut)" }} role="status">
        {catalog.error ? <span style={{ color: "var(--warn)" }}>{catalog.error}</span>
          : !catalog.models ? "Asking Hugging Face…"
          : <>{catalog.models.length ? "More from " : "Nothing published yet at "}<a href="https://huggingface.co/sarissio" target="_blank" rel="noreferrer" style={{ color: "var(--ink-mut)" }}>huggingface.co/sarissio</a></>}
      </div>
    </div>
  )
}
