import { useCard } from "@/lib/card"
import { useEffect, useState, type ReactNode } from "react"
import { BaseLogo } from "@/components/BaseLogo"
import { Table, td } from "@/components/bits"
import { Room } from "@/components/Room"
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

/** One model as a line of the list. The line opens it; its button does only its own thing. */
function Line({ file, title, model, size, context, kind, children }: { file: string; title: string; model: Model | Published; size: string; context: ReactNode; kind: string; children: ReactNode }) {
  return (
    <tr className="cursor-pointer row-hover" onClick={() => navigate(to("models", file))}>
      <td className={`${td} max-w-0 w-full`}>
        <div className="flex items-center gap-3">
          <BaseLogo base={model.base} name={title} size="size-9" />
          <div className="min-w-0">
            <a href={to("models", file)} className="block truncate text-[13px] font-semibold" style={{ color: "var(--ink)" }} title={title}>{title}</a>
            <div className="mono truncate text-[11px] mt-0.5" style={{ color: "var(--ink-mut)" }} title={`${model.base} · ${file}`}>{model.base || file}</div>
          </div>
        </div>
      </td>
      <td className={`${td} mono text-[12px] whitespace-nowrap`}>{size}</td>
      <td className={`${td} mono text-[12px] whitespace-nowrap`}>{context}</td>
      <td className={`${td} text-[12px] whitespace-nowrap`}>{kind}</td>
      <td className={`${td} text-right whitespace-nowrap`}><span onClick={(e) => e.stopPropagation()}>{children}</span></td>
    </tr>
  )
}

/** A green dot and what the model is doing on the card. */
function InUse({ children }: { children: ReactNode }) {
  return (
    <span className="inline-flex items-center gap-1.5 text-[12px] font-medium" style={{ color: "var(--ok)" }}>
      <span className="dot" style={{ width: 6, height: 6, background: "var(--ok)" }} />{children}
    </span>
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
  // A model never serves more than it can hold, whatever the server is set to.
  const tokens = (said: string) => parseFloat(said) * (/m/i.test(said) ? 1024 : 1)
  if (!own || own === set) return <>{set}</>
  return <>{tokens(set) > tokens(own) ? own : `${set} of ${own}`}</>
}

function Offered({ m, catalog }: { m: Published; catalog: ReturnType<typeof useCatalog> }) {
  const context = useModelContext(m.repo)
  return (
    <Line file={m.file} title={m.repo.split("/")[1]} model={m} size={gigabytes(m.bytes)} context={context || "not stated"} kind={modality(m)}>
      <Fetch model={m} catalog={catalog} />
    </Line>
  )
}

export function Models({ status, ui }: { status: Status; ui: Ui }) {
  const gpuCard = useCard()
  const [query, setQuery] = useState("")
  const catalog = useCatalog()
  const [sizing, setSizing] = useState(false)
  const found = (text: string, m: { base: string; vision: boolean; reasoning: boolean }) =>
    `${text} ${m.base} ${m.vision ? "vision" : ""} ${m.reasoning ? "reasoning" : ""}`.toLowerCase().includes(query.trim().toLowerCase())
  // A file that is one of the published ones goes by its repository's name, as it did before download.
  const repoOf = (file: string) => catalog.models?.find((m) => m.file === file)?.repo
  const rows = status.models.filter((m) => found(`${repoOf(m.file) ?? ""} ${m.file} local`, m))
  // A published model that is already on the server is its local row.
  // The catalogue holds Radiance's files.
  const offered = (status.sglang ? [] : catalog.models ?? []).filter((m) => !status.models.some((local) => local.file === m.file))
  const published = offered.filter((m) => found(`${m.repo} ${m.file}`, m))
  const used = status.models.reduce((sum, m) => sum + m.bytes, 0)

  const second = status.models.find((m) => m.file === status.settings.second)
  const short = (file: string) => (repoOf(file) ?? file.replace(/\.rad$/, "")).split("/").pop()!

  const vram = status.engine?.vram ?? {}
  const gib = (bytes: number) => `${(bytes / 2 ** 30).toFixed(1)} GB`
  // The model that writes, then the one that decides, then the rest.
  const place = (file: string) => (file === status.settings.model ? 0 : file === status.settings.second ? 1 : 2)
  const sorted = [...rows].sort((x, y) => place(x.file) - place(y.file))
  const sizable = !!second && status.settings.split !== "each"

  return (
    <div className="flex flex-col min-h-full" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-8 pt-7 pb-5">
        <h1 className="text-[20px] font-semibold tracking-[-0.025em] m-0">Models</h1>
        <div className="mono text-[11.5px] mt-1" style={{ color: "var(--ink-mut)" }}>
          {gigabytes(used)} in models{status.disk && ` · ${gigabytes(status.disk.free)} free on disk`}
          {status.gpu && ` · ${gpuCard.short} (${(status.gpu.total / 2 ** 30).toFixed(1)} GB VRAM)`}
        </div>
      </div>

      <div className="px-8 pb-4 b-b flex items-center justify-between gap-3 flex-wrap">
        <span className="text-[12px]" style={{ color: "var(--ink-mut)" }}>
          {status.models.length} local{!!offered.length && ` · ${offered.length} to download`}
        </span>
        <div className="flex items-center gap-2">
          <input type="text" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search models..." className="h-[32px] w-[200px]" />
          {!status.sglang && <button className="btn btn-sm" onClick={() => catalog.list(true)} title="Ask huggingface.co/sarissio again">Refresh</button>}
        </div>
      </div>

      {second && status.gpu && vram.qwen4 > 0 && vram.d1 > 0 && (
        <div className="px-8 py-3.5 b-b">
          <div className="flex items-center gap-3 flex-wrap text-[12px]">
            <b className="mono">{(status.gpu.used / 2 ** 30).toFixed(1)} of {gib(status.gpu.total)}</b>
            <span style={{ color: "var(--ink-mut)" }}>
              {short(status.settings.model)} writes {gib(vram.qwen4)} · {second.base.split("/").pop() || short(second.file)} decides {gib(vram.d1)}
              {status.engine?.kv_tokens_total ? ` · chat memory ${k(status.engine.kv_tokens_total)}` : ""}
            </span>
            {sizable && <button className="btn btn-sm ml-auto" aria-expanded={sizing} onClick={() => setSizing(!sizing)}>{sizing ? "Close" : "Change size"}</button>}
          </div>
          {sizable && sizing && <Room status={status} ui={ui} close={() => setSizing(false)} />}
          <div className="h-[6px] rounded-[3px] overflow-hidden flex gap-[2px] mt-2.5" style={{ background: "var(--bg-hover)" }}>
            <div style={{ width: `${(100 * vram.qwen4) / status.gpu.total}%`, background: "var(--ink)" }} />
            <div style={{ width: `${(100 * vram.d1) / status.gpu.total}%`, background: "var(--accent)" }} />
          </div>
        </div>
      )}

      {!!(sorted.length || published.length) && (
        <Table head={[["Model"], ["Size"], ["Context"], ["Modality"], ["", true]]}>
          {sorted.map((m) => {
            const decides = m.task === "decision"
            return (
              <Line key={m.file} file={m.file} title={(repoOf(m.file) ?? modelName(m)).split("/").pop()!} model={m} size={gigabytes(m.bytes)}
                context={decides ? "4k" : <Served repo={repoOf(m.file)} set={k(status.settings.context)} />} kind={decides ? "Decisions" : modality(m)}>
                {m.file === status.settings.model ? <InUse>{second ? "Writes" : "Loaded"}</InUse>
                  : m.file === status.settings.second ? (
                    <span className="inline-flex items-center gap-3">
                      <InUse>Decides</InUse>
                      <button className="btn btn-sm" onClick={() => ui.apply({ second: "" }, `Remove ${short(m.file)} from the mix?`)}>Remove</button>
                    </span>
                  ) : decides ? (
                    <button className="btn btn-sm" onClick={() => ui.apply({ second: m.file }, `Load ${short(m.file)} beside ${short(status.settings.model)}?`)}>Add to mix</button>
                  ) : (
                    <button className="btn btn-sm" onClick={() => ui.apply({ model: m.file }, `Load ${m.file}?`)}>Load</button>
                  )}
              </Line>
            )
          })}
          {published.map((m) => (
            <Offered key={`${m.repo}/${m.file}`} m={m} catalog={catalog} />
          ))}
        </Table>
      )}
      {!rows.length && !published.length && (
        <div className="py-16 text-center" style={{ color: "var(--ink-mut)" }}>No models found.</div>
      )}

      <div className="px-8 py-4 text-[12px]" style={{ color: "var(--ink-mut)" }} role="status">
        {status.sglang ? <>A model is a folder with its config.json, in <span className="mono">~/.local/share/sarissio/models</span></>
          : catalog.error ? <span style={{ color: "var(--warn)" }}>{catalog.error}</span>
          : !catalog.models ? "Asking Hugging Face…"
          : <>{catalog.models.length ? "More from " : "Nothing published yet at "}<a href="https://huggingface.co/sarissio" target="_blank" rel="noreferrer" style={{ color: "var(--ink-mut)" }}>huggingface.co/sarissio</a></>}
      </div>
    </div>
  )
}
