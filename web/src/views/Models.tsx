import { ChevronRight } from "lucide-react"
import { useState } from "react"
import { ModelTags } from "@/components/ModelTags"
import { SERVED } from "@/lib/agents"
import { k } from "@/lib/format"
import { navigate, to } from "@/lib/router"
import type { Model, Status } from "@/lib/studio"
import type { Ui } from "@/App"
import { Fetch, useCatalog } from "./Catalog"

export const gigabytes = (bytes: number) => `${(bytes / 1e9).toFixed(1)} GB`
export const modelName = (m: Model) => m.file.replace(/\.rad$/, "")
export const vision = (m: Model) => m.vision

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

      <div className="overflow-x-auto">
        <table className="w-full text-left border-collapse">
          <thead>
            <tr className="b-b text-[11px] font-medium" style={{ color: "var(--ink-mut)" }}>
              <th className="py-2.5 pl-8 pr-4 font-medium">Model</th>
              <th className="py-2.5 px-4 font-medium">Format</th>
              <th className="py-2.5 px-4 font-medium text-right">Size</th>
              <th className="py-2.5 pl-4 pr-8 font-medium text-right">Status</th>
            </tr>
          </thead>
          <tbody className="divide-y">
            {rows.map((m) => (
              <tr key={m.file} className="row-hover cursor-pointer" onClick={() => navigate(to("models", m.file))}>
                <td className="py-3.5 pl-8 pr-4">
                  <a href={to("models", m.file)} className="text-[13px] font-medium" style={{ color: "var(--ink)" }}>{repoOf(m.file) ?? modelName(m)}</a>
                  <div className="mono text-[11px] mt-0.5" style={{ color: "var(--ink-mut)" }}>served as {SERVED} · {m.file}</div>
                  <ModelTags model={m} local />
                </td>
                <td className="py-3.5 px-4 mono text-[11.5px]" style={{ color: "var(--ink-sec)" }}>
                  RAD · {k(status.settings.context)}
                </td>
                <td className="py-3.5 px-4 mono text-[12px] text-right">{gigabytes(m.bytes)}</td>
                <td className="py-3.5 pl-4 pr-8 text-right whitespace-nowrap">
                  <span className="inline-flex items-center gap-3 justify-end">
                    {m.file === status.settings.model ? (
                      <span className="inline-flex items-center gap-1.5 text-[12px] font-medium" style={{ color: "var(--ok)" }}>
                        <span className="dot" style={{ width: 6, height: 6, background: "var(--ok)" }} />Loaded
                      </span>
                    ) : (
                      <button className="btn btn-sm" onClick={(e) => (e.stopPropagation(), ui.apply({ model: m.file }, `Load ${m.file}?`))}>Load</button>
                    )}
                    <ChevronRight size={13} style={{ color: "var(--ink-mut)" }} />
                  </span>
                </td>
              </tr>
            ))}
            {published.map((m) => (
              <tr key={`${m.repo}/${m.file}`} className="row-hover cursor-pointer" onClick={() => navigate(to("models", m.file))}>
                <td className="py-3.5 pl-8 pr-4">
                  <a href={to("models", m.file)} className="text-[13px] font-medium" style={{ color: "var(--ink)" }}>{m.repo}</a>
                  <div className="mono text-[11px] mt-0.5" style={{ color: "var(--ink-mut)" }}>{m.file}</div>
                  <ModelTags model={m} />
                </td>
                <td className="py-3.5 px-4 mono text-[11.5px]" style={{ color: "var(--ink-sec)" }}>RAD</td>
                <td className="py-3.5 px-4 mono text-[12px] text-right">{gigabytes(m.bytes)}</td>
                <td className="py-3.5 pl-4 pr-8 text-right whitespace-nowrap">
                  <span className="inline-flex items-center gap-3 justify-end">
                    {/* The button's click is its own: it does not also open the row. */}
                    <span onClick={(e) => e.stopPropagation()}><Fetch model={m} catalog={catalog} /></span>
                    <ChevronRight size={13} style={{ color: "var(--ink-mut)" }} />
                  </span>
                </td>
              </tr>
            ))}
            {!rows.length && !published.length && (
              <tr><td colSpan={4} className="py-16 text-center" style={{ color: "var(--ink-mut)" }}>No models found.</td></tr>
            )}
          </tbody>
        </table>
      </div>

      <div className="px-8 py-4 text-[12px]" style={{ color: "var(--ink-mut)" }} role="status">
        {catalog.error ? <span style={{ color: "var(--warn)" }}>{catalog.error}</span>
          : !catalog.models ? "Asking Hugging Face…"
          : <>{catalog.models.length ? "More from " : "Nothing published yet at "}<a href="https://huggingface.co/sarissio" target="_blank" rel="noreferrer" style={{ color: "var(--ink-mut)" }}>huggingface.co/sarissio</a></>}
      </div>
    </div>
  )
}
