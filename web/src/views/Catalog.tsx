import { useCallback, useEffect, useState } from "react"
import { type Tagged } from "@/components/ModelTags"
import { remote } from "@/lib/studio"
import { gigabytes } from "./Models"

export type Published = Tagged & { repo: string; file: string; bytes: number; installed: boolean; folder?: boolean }
type Download = { file: string | null; bytes?: number; got?: number; state?: "running" | "ok" | "failed" | "stopped"; error?: string }

/** The models published under huggingface.co/sarissio, and the download in hand. */
export function useCatalog() {
  const [models, setModels] = useState<Published[] | null>(null)
  const [download, setDownload] = useState<Download>({ file: null })
  const [error, setError] = useState("")

  // The server keeps Hugging Face's answer for an hour; `fresh` asks it again.
  const list = useCallback(async (fresh = false) => {
    setError("")
    const r = await remote<{ models: Published[] }>("hub", { do: "list", fresh })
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
    const r = await remote<{ error?: string }>("hub", model.folder ? { do: "download-model", repo: model.repo } : { do: "download", repo: model.repo, file: model.file })
    if (r.error) return setError(r.error)
    await follow()
  }

  async function cancel() {
    await remote("hub", { do: "cancel" })
    await follow()
  }

  return { models, download, error, running, list, start, cancel }
}

/** Where a model that is not on the server yet stands, and what can be done about it. */
export function Fetch({ model, catalog, primary }: { model: Published; catalog: ReturnType<typeof useCatalog>; primary?: boolean }) {
  const { download, running, start, cancel } = catalog
  const mine = download.file === model.file
  const done = mine && model.bytes ? Math.min(100, Math.round((100 * (download.got ?? 0)) / model.bytes)) : 0
  return (
    <span className="inline-flex items-center gap-3 justify-end">
      {mine && running ? <>
          <span className="mono text-[12px]">{done}% · {gigabytes(download.got ?? 0)}</span>
          <button className="btn btn-sm" onClick={cancel}>Stop</button>
        </>
      : <>
          {mine && download.state === "failed" && <span className="text-[12px]" style={{ color: "var(--err)" }}>Download failed</span>}
          <button className={primary ? "btn btn-primary" : "btn btn-sm"} disabled={running} onClick={() => start(model)}>{!mine || download.state === "ok" ? "Download" : download.state === "failed" ? "Retry" : "Resume"}</button>
        </>}
    </span>
  )
}
