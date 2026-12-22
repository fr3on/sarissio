import { useCallback, useEffect, useState } from "react"
import { ModelTags, type Tagged } from "@/components/ModelTags"
import { remote } from "@/lib/studio"
import { gigabytes } from "./Models"

type Published = Tagged & { repo: string; file: string; bytes: number; installed: boolean }
type Download = { file: string | null; bytes?: number; got?: number; state?: "running" | "ok" | "failed" | "stopped"; error?: string }

const muted = { color: "var(--ink-mut)" }

/** The models published under huggingface.co/sarissio, to download to the server. */
export function Catalog() {
  const [models, setModels] = useState<Published[] | null>(null)
  const [download, setDownload] = useState<Download>({ file: null })
  const [error, setError] = useState("")

  const list = useCallback(async () => {
    setError("")
    const r = await remote<{ models: Published[] }>("hub", { do: "list" })
    if (r.error) return setError(r.error)
    setModels(r.models)
  }, [])
  const follow = useCallback(async () => {
    const r = await remote<Download>("hub", { do: "state" })
    if (!r.error) setDownload(r)
  }, [])

  const running = download.state === "running"
  useEffect(() => void list(), [list])
  useEffect(() => {
    void follow()
    if (!running) return
    const timer = setInterval(follow, 3000)
    return () => clearInterval(timer)
  }, [follow, running])
  useEffect(() => {
    if (download.state === "ok") void list()
  }, [download.state, list])

  async function start(model: Published) {
    setError("")
    const r = await remote<{ error?: string }>("hub", { do: "download", repo: model.repo, file: model.file })
    if (r.error) return setError(r.error)
    await follow()
  }

  return (
    <div className="mt-8">
      <div className="px-8 pb-3 b-b flex items-center justify-between gap-3 flex-wrap">
        <span className="text-[12px]" style={muted}>
          <b className="font-semibold" style={{ color: "var(--ink)" }}>From Sarissio</b> · <a href="https://huggingface.co/sarissio" target="_blank" rel="noreferrer" style={muted}>huggingface.co/sarissio</a>
        </span>
        <button className="btn btn-sm" onClick={list}>Refresh</button>
      </div>
      {error && <div className="px-8 py-3 text-[12px]" role="status" style={{ color: "var(--warn)" }}>{error}</div>}
      {models && !models.length && <div className="px-8 py-10 text-center text-[13px]" style={muted}>No models published there yet.</div>}
      {!models && !error && <div className="px-8 py-10 text-center text-[13px]" style={muted}>Asking Hugging Face…</div>}
      <div className="divide-y">
        {models?.map((m) => {
          const mine = download.file === m.file
          const done = mine && m.bytes ? Math.min(100, Math.round((100 * (download.got ?? 0)) / m.bytes)) : 0
          return (
            <div key={`${m.repo}/${m.file}`} className="px-8 py-3.5 flex items-center justify-between gap-4 flex-wrap">
              <div className="min-w-0">
                <div className="text-[13px] font-medium">{m.repo}</div>
                <div className="mono text-[11px] mt-0.5" style={muted}>{m.file} · {gigabytes(m.bytes)}</div>
                <ModelTags model={m} />
              </div>
              <div className="flex items-center gap-3">
                {m.installed ? <span className="text-[12px]" style={muted}>On the server</span>
                  : mine && running ? <>
                      <span className="mono text-[12px]">{done}% · {gigabytes(download.got ?? 0)}</span>
                      <button className="btn btn-sm" onClick={async () => { await remote("hub", { do: "cancel" }); await follow() }}>Stop</button>
                    </>
                  : <>
                      {mine && download.state === "failed" && <span className="text-[12px]" style={{ color: "var(--err)" }}>Download failed</span>}
                      <button className="btn btn-sm" disabled={running} onClick={() => start(m)}>{!mine || download.state === "ok" ? "Download" : download.state === "failed" ? "Retry" : "Resume"}</button>
                    </>}
              </div>
            </div>
          )
        })}
      </div>
    </div>
  )
}
