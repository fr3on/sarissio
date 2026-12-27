import { useCard } from "@/lib/card"
import { useEffect, useState, type ReactNode } from "react"
import { BaseLogo } from "@/components/BaseLogo"
import { Table, td } from "@/components/bits"
import { Room } from "@/components/Room"
import { frontMatter } from "@/components/Markdown"
import { k } from "@/lib/format"
import { navigate, to } from "@/lib/router"
import { AMD_ONLY, remote, type Model, type Status } from "@/lib/studio"
import type { Ui } from "@/App"
import { Fetch, useCatalog, type Published } from "./Catalog"

export const gigabytes = (bytes: number) => `${(bytes / 1e9).toFixed(1)} GB`
export const modelName = (m: Model) => m.file.replace(/\.rad$/, "")
export const vision = (m: Model) => m.vision

const modality = (m: { vision: boolean }) => (m.vision ? "Text + Vision" : "Text only")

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

type Folder = { name: string; bytes: number; fit?: Fit | null }

/** The context the model itself takes, as its published card states it. */
function useModelContext(repo: string) {
  const [context, setContext] = useState("")
  useEffect(() => {
    if (repo) void remote<{ readme: string }>("hub", { do: "card", repo }).then((r) => r.error || setContext(frontMatter(r.readme).fields.context ?? ""))
  }, [repo])
  return context
}

export interface Fit { level: "good" | "limited" | "no"; format: string; why: string }

const FIT = { good: ["Recommended", "var(--ok)"], limited: ["Works, with limits", "var(--warn)"], no: ["Won't run", "var(--err)"] } as const

/** How a model suits this server's card. */
export function FitNote({ fit }: { fit?: Fit | null }) {
  if (!fit) return null
  const [label, color] = FIT[fit.level]
  return <span className="block truncate text-[11px] mt-0.5" style={{ color }} title={fit.why}>{label}{fit.format && ` · ${fit.format}`}</span>
}

/** Recommended first, what cannot run last. */
export const rank = (fit?: Fit | null) => (fit ? { good: 0, limited: 1, no: 2 }[fit.level] : 1)

export interface Nvidia { fit?: Fit | null; task: string; repo: string; bytes: number; context: number; vision: boolean; reasoning: boolean; base: string; installed: boolean }

/** The models SGLang can run, as last saved on the server. They are listed, not downloaded here. */
export function useNvidia() {
  const [list, setList] = useState<{ models?: Nvidia[]; saved?: number | null; error?: string }>({})
  const load = (fresh?: boolean) => {
    void remote<{ models: Nvidia[]; saved: number | null }>("hub", { do: "nvidia", fresh: !!fresh }).then((r) =>
      setList((old) => (r.error ? { ...old, error: r.error } : { models: r.models, saved: r.saved })))
  }
  useEffect(() => load(), [])
  return { ...list, load }
}

const ago = (seconds: number) => {
  const minutes = Math.max(0, Math.round((Date.now() / 1000 - seconds) / 60))
  return minutes < 1 ? "just now" : minutes < 60 ? `${minutes} min ago` : minutes < 2880 ? `${Math.round(minutes / 60)} h ago` : `${Math.round(minutes / 1440)} days ago`
}

/** A listed NVIDIA model that can be fetched in the background, or is already on the server. */
export function NvidiaFetch({ m, catalog, primary }: { m: Nvidia; catalog: ReturnType<typeof useCatalog>; primary?: boolean }) {
  if (m.installed) return <span className="text-[12px]" style={{ color: "var(--ok)" }}>Downloaded</span>
  return <Fetch model={{ ...m, file: m.repo.split("/")[1], folder: true }} catalog={catalog} primary={primary} />
}

/** What the server gives each chat, and what the model itself takes when that is more. */
function Served({ repo, set }: { repo: string | undefined; set: string }) {
  const own = useModelContext(repo ?? "")
  // A model never serves more than it can hold, whatever the server is set to.
  const tokens = (said: string) => parseFloat(said) * (/m/i.test(said) ? 1024 : 1)
  if (!own || own === set) return <>{set}</>
  return <>{tokens(set) > tokens(own) ? own : `${set} of ${own}`}</>
}

function Offered({ m, catalog, refuse }: { m: Published; catalog: ReturnType<typeof useCatalog>; refuse?: () => void }) {
  const context = useModelContext(m.repo)
  return (
    <Line file={m.file} title={m.repo.split("/")[1]} model={m} size={gigabytes(m.bytes)} context={context || "not stated"} kind={modality(m)}>
      {refuse && m.installed ? <button className="btn btn-sm" onClick={refuse}>Load</button> : <Fetch model={m} catalog={catalog} />}
    </Line>
  )
}

export function Models({ status, ui }: { status: Status; ui: Ui }) {
  const gpuCard = useCard()
  const [query, setQuery] = useState("")
  const catalog = useCatalog()
  const [sizing, setSizing] = useState(false)
  const nvidia = useNvidia()
  useEffect(() => {
    if (catalog.download.state === "ok") nvidia.load()
  }, [catalog.download.state])
  const [chosen, setTab] = useState<"amd" | "nvidia">()
  // The tab of the engine this server runs.
  const tab = chosen ?? (status.sglang || status.nvidia_only ? "nvidia" : "amd")
  const found = (text: string, m: { base: string; vision: boolean; reasoning: boolean }) =>
    `${text} ${m.base} ${m.vision ? "vision" : ""} ${m.reasoning ? "reasoning" : ""}`.toLowerCase().includes(query.trim().toLowerCase())
  // A file that is one of the published ones goes by its repository's name, as it did before download.
  const repoOf = (file: string) => catalog.models?.find((m) => m.file === file)?.repo
  // Files on the server belong to the engine that loaded them.
  const local = (side: "amd" | "nvidia") => ((side === "nvidia") === !!status.sglang ? status.models : [])
  const rows = local(tab).filter((m) => found(`${repoOf(m.file) ?? ""} ${m.file} local`, m))
  // A published model that is already on the server is its local row.
  // The catalogue holds Radiance's files.
  const offered = (catalog.models ?? []).filter((m) => !status.models.some((local) => local.file === m.file))
  const published = tab === "amd" ? offered.filter((m) => found(`${m.repo} ${m.file}`, m)) : []
  // A listed NVIDIA model whose folder is on the server is its local row.
  const missing = (nvidia.models ?? []).filter((m) => !status.models.some((have) => have.file === m.repo.split("/")[1]))
  const listed = tab === "nvidia" ? missing.filter((m) => found(m.repo, m)).sort((x, y) => rank(x.fit) - rank(y.fit)) : []
  const onNvidia = !!status.sglang || !!status.nvidia_only
  // Until SGLang is in use, the status names no model folders; they are asked for here.
  const [folders, setFolders] = useState<Folder[]>([])
  useEffect(() => {
    if (status.sglang || !status.nvidia_only) return
    void remote<{ error?: string; models?: Folder[] }>("engines", { do: "list" }).then((r) => setFolders(r.models ?? []))
  }, [status.sglang, status.nvidia_only, catalog.download.state])
  const [loading, setLoading] = useState("")
  // As on an AMD server: asked first, then loaded from this page.
  function load(name: string, fit?: Fit | null) {
    if (fit?.level === "no") return ui.toast(fit.why)
    const engine = (installed: boolean) => (installed ? undefined : ui.toast("Install SGLang first, under Settings."))
    void remote<{ engines?: { id: string; installed: boolean }[] }>("engines", { do: "list" }).then((r) => {
      if (!r.engines?.find((e) => e.id === "sglang")?.installed) return engine(false)
      ui.confirm({ title: `Load ${name}?`, text: `${fit?.level === "limited" ? `${fit.why} ` : ""}SGLang starts with this model. It takes a few minutes.`, yes: "Load", run: () => {
        setLoading(name)
        void remote<{ error?: string; restored?: boolean }>("engines", { do: "use", engine: "sglang", model: name }).then((said) => {
          setLoading("")
          if (said.error || said.restored) ui.toast(said.error ?? "The model did not load. The server's logs say why.")
        })
      } })
    })
  }
  // One that is also published is its published row, marked as downloaded.
  const idle = status.sglang ? [] : folders.filter((f) => !(nvidia.models ?? []).some((m) => m.repo.split("/")[1] === f.name))
  const onDisk = tab === "nvidia" ? idle.filter((f) => f.name.toLowerCase().includes(query.trim().toLowerCase())).sort((x, y) => rank(x.fit) - rank(y.fit)) : []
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
        <div className="flex items-center gap-4 text-[12.5px]" role="tablist" aria-label="Models by card">
          {([["amd", "AMD · Radiance", local("amd").length + offered.length], ["nvidia", "NVIDIA · SGLang", local("nvidia").length + missing.length + idle.length]] as const).map(([id, label, count]) => (
            <button key={id} role="tab" aria-selected={tab === id} onClick={() => setTab(id)} className="bg-transparent border-0 p-0 pb-1 cursor-pointer"
              style={{ color: tab === id ? "var(--ink)" : "var(--ink-mut)", fontWeight: tab === id ? 600 : 400, borderBottom: `2px solid ${tab === id ? "var(--ink)" : "transparent"}` }}>
              {label} <span className="mono text-[11px]">{count}</span>
            </button>
          ))}
        </div>
        <div className="flex items-center gap-2">
          <input type="text" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search models..." className="h-[32px] w-[200px]" />
          {tab === "nvidia" && nvidia.saved && <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>Saved for offline · {ago(nvidia.saved)}</span>}
          <button className="btn btn-sm" onClick={() => (tab === "amd" ? catalog.list(true) : nvidia.load(true))} title="Ask Hugging Face again">Refresh</button>
        </div>
      </div>

      {tab === (status.sglang ? "nvidia" : "amd") && second && status.gpu && vram.qwen4 > 0 && vram.d1 > 0 && (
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

      {!!(sorted.length || published.length || listed.length || onDisk.length) && (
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
                    <button className="btn btn-sm" onClick={() => (status.nvidia_only && !status.sglang ? ui.toast(AMD_ONLY) : ui.apply({ model: m.file }, `Load ${m.file}?`))}>Load</button>
                  )}
              </Line>
            )
          })}
          {published.map((m) => (
            <Offered key={`${m.repo}/${m.file}`} m={m} catalog={catalog} refuse={status.nvidia_only ? () => ui.toast(AMD_ONLY) : undefined} />
          ))}
          {onDisk.map((f) => (
            <tr key={f.name} className="row-hover">
              <td className={`${td} max-w-0 w-full`}>
                <div className="flex items-center gap-3">
                  <BaseLogo base="" name={f.name} size="size-9" />
                  <div className="min-w-0">
                    <span className="block truncate text-[13px] font-semibold">{f.name}</span>
                    <div className="mono truncate text-[11px] mt-0.5" style={{ color: "var(--ink-mut)" }}>On this server</div>
                    <FitNote fit={f.fit} />
                  </div>
                </div>
              </td>
              <td className={`${td} mono text-[12px] whitespace-nowrap`}>{gigabytes(f.bytes)}</td>
              <td className={`${td} mono text-[12px] whitespace-nowrap`}>—</td>
              <td className={`${td} text-[12px] whitespace-nowrap`}>—</td>
              <td className={`${td} text-right whitespace-nowrap`}>
                <button className="btn btn-sm" disabled={loading !== ""} onClick={() => load(f.name, f.fit)}>{loading === f.name ? "Loading…" : "Load"}</button>
              </td>
            </tr>
          ))}
          {listed.map((m) => (
            <tr key={m.repo} className="cursor-pointer row-hover" onClick={() => navigate(to("models", m.repo.split("/")[1]))}>
              <td className={`${td} max-w-0 w-full`}>
                <div className="flex items-center gap-3">
                  <BaseLogo base={m.base} name={m.repo.split("/")[1]} size="size-9" />
                  <div className="min-w-0">
                    <a href={to("models", m.repo.split("/")[1])} className="block truncate text-[13px] font-semibold" style={{ color: "var(--ink)" }}>{m.repo.split("/")[1]}</a>
                    <div className="mono truncate text-[11px] mt-0.5" style={{ color: "var(--ink-mut)" }}>{m.base || m.repo}</div>
                    <FitNote fit={m.fit} />
                  </div>
                </div>
              </td>
              <td className={`${td} mono text-[12px] whitespace-nowrap`}>{gigabytes(m.bytes)}</td>
              <td className={`${td} mono text-[12px] whitespace-nowrap`}>{m.context ? k(m.context) : "not stated"}</td>
              <td className={`${td} text-[12px] whitespace-nowrap`}>{modality(m)}</td>
              <td className={`${td} text-right whitespace-nowrap`} onClick={(e) => e.stopPropagation()}>
                {onNvidia ? <NvidiaFetch m={m} catalog={catalog} /> : <span className="text-[12px]" style={{ color: "var(--ink-mut)" }}>Needs an NVIDIA card</span>}
              </td>
            </tr>
          ))}
        </Table>
      )}
      {!rows.length && !published.length && !listed.length && !onDisk.length && (
        <div className="mx-8 my-6 rounded-[12px] px-6 py-12 text-center" style={{ border: "1px dashed var(--line)" }}>
          <div className="text-[14px] font-semibold">{query.trim() ? "No models match your search" : tab === "nvidia" ? "No NVIDIA models to show yet" : "No models to show yet"}</div>
          {!query.trim() && tab === "nvidia" && (
            <>
              <p className="text-[12.5px] mt-1.5 mb-0" style={{ color: "var(--ink-mut)" }}>
                {status.sglang ? <>Put a model folder in <span className="mono">~/.local/share/sarissio/models</span> and it shows here.</> : "Models already on this server show here once SGLang is in use."}
              </p>
              {!status.sglang && <a href="/settings" className="btn btn-sm mt-4 inline-block">Set up the engine</a>}
            </>
          )}
        </div>
      )}

      <div className="px-8 py-4 text-[12px]" style={{ color: "var(--ink-mut)" }} role="status">
        {tab === "nvidia" ? nvidia.error ? <span style={{ color: "var(--warn)" }}>{nvidia.error}</span>
          : !nvidia.models ? "Asking Hugging Face…"
          : <>{nvidia.models.length ? "More from " : "Nothing published for NVIDIA yet at "}<a href="https://huggingface.co/sarissio" target="_blank" rel="noreferrer" style={{ color: "var(--ink-mut)" }}>huggingface.co/sarissio</a></>
          : status.sglang ? <>A model is a folder with its config.json, in <span className="mono">~/.local/share/sarissio/models</span></>
          : catalog.error ? <span style={{ color: "var(--warn)" }}>{catalog.error}</span>
          : !catalog.models ? "Asking Hugging Face…"
          : <>{catalog.models.length ? "More from " : "Nothing published yet at "}<a href="https://huggingface.co/sarissio" target="_blank" rel="noreferrer" style={{ color: "var(--ink-mut)" }}>huggingface.co/sarissio</a></>}
      </div>
    </div>
  )
}
