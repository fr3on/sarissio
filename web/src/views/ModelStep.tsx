import { useEffect, useRef, useState, type ReactNode } from "react"
import { AMD_ONLY, remote, type Settings, type Status } from "@/lib/studio"
import { Fetch, type useCatalog } from "./Catalog"
import { gigabytes } from "./Models"

/** Speed of one agent as measured on one R9700; other models have not been measured. */
const MEASURED: Record<string, number> = { "qwen4-35b-a3b-q4.rad": 138 }

function Meter({ share }: { share: number }) {
  return (
    <span className="block h-[6px] rounded-full overflow-hidden my-1" style={{ background: "var(--bg-hover)" }}>
      <span className="block h-full" style={{ width: `${Math.min(100, share)}%`, background: "var(--ink)" }} />
    </span>
  )
}

/** The size of the file. It is not what the card holds: some models keep large tables in system memory. */
function Size({ bytes }: { bytes: number }) {
  return (
    <span className="ml-auto shrink-0 text-right block">
      <span className="mono text-[12px] block">{gigabytes(bytes)}</span>
      <span className="block text-[11.5px]" style={{ color: "var(--ink-mut)" }}>on disk</span>
    </span>
  )
}

function Row({ on, children }: { on?: boolean; children: ReactNode }) {
  return <span className="flex items-center gap-3 rounded-[12px] b-all p-4" style={{ background: "var(--bg-canvas)", ...(on ? { borderColor: "var(--ink)", boxShadow: "0 0 0 1px var(--ink)" } : {}) }}>{children}</span>
}

/** The models on the server to choose from, and the published ones to fetch while setup goes on. */
export function ModelList({ status, chosen, choose, catalog }: { status: Status; chosen: string; choose: (file: string) => void; catalog: ReturnType<typeof useCatalog> }) {
  const published = catalog.models ?? []
  const local = status.models.filter((m) => m.task !== "decision")
  const offered = published.filter((m) => m.task !== "decision" && !status.models.some((l) => l.file === m.file))
  const name = (file: string) => published.find((m) => m.file === file)?.repo.split("/")[1] ?? file.replace(/\.rad$/, "")
  const { download, running } = catalog
  const got = useRef<{ at: number; bytes: number } | null>(null)
  if (!running) got.current = null
  else if (!got.current && download.got) got.current = { at: Date.now(), bytes: download.got }

  return (
    <div className="flex flex-col gap-2">
      {local.map((m) => (
        <label key={m.file} className="block cursor-pointer">
          <Row on={chosen === m.file}>
            <input type="radio" name="onboard-model" checked={chosen === m.file} onChange={() => choose(m.file)} />
            <span className="min-w-0 flex-1">
              <span className="flex items-center gap-2 flex-wrap text-[14px] font-semibold">{name(m.file)}
                {status.settings.model === m.file && <span className="text-[10.5px] font-medium rounded-full px-2 py-0.5" style={{ background: "var(--ok-soft)", color: "var(--ok)" }}>Running now</span>}
              </span>
              <span className="block text-[11.5px]" style={{ color: "var(--ink-mut)" }}>{m.vision ? "Reads images" : "Text only"} · {MEASURED[m.file] ? `${MEASURED[m.file]} tok/s for one agent` : "speed not measured"}</span>
            </span>
            <Size bytes={m.bytes} />
          </Row>
        </label>
      ))}
      {offered.map((m) => {
        const mine = download.file === m.file && running
        const done = mine && m.bytes ? Math.min(100, Math.round((100 * (download.got ?? 0)) / m.bytes)) : 0
        const since = got.current && (download.got ?? 0) > got.current.bytes ? (Date.now() - got.current.at) / ((download.got ?? 0) - got.current.bytes) : 0
        const minutes = since ? Math.max(1, Math.round((since * (m.bytes - (download.got ?? 0))) / 60000)) : 0
        return (
          <Row key={m.file}>
            <span className="min-w-0 flex-1">
              <span className="block text-[14px] font-semibold truncate">{name(m.file)}</span>
              {mine && <Meter share={done} />}
              <span className="block text-[11.5px]" style={{ color: "var(--ink-mut)" }}>
                {mine ? `${gigabytes(download.got ?? 0)} of ${gigabytes(m.bytes)}${minutes ? ` · about ${minutes} min left` : ""} · keeps going if you close this page` : `Not downloaded · ${gigabytes(m.bytes)}`}
              </span>
            </span>
            <span className="shrink-0"><Fetch model={m} catalog={catalog} /></span>
          </Row>
        )
      })}
      {catalog.error && <div role="alert" className="text-[12px]" style={{ color: "var(--err)" }}>{catalog.error}</div>}
      {running && <div className="text-[11.5px]" style={{ color: "var(--ink-mut)" }}>{name(status.settings.model)} stays running until the download finishes. Then you can switch to it.</div>}
    </div>
  )
}

type State = { file: string | null; bytes?: number; got?: number; state?: string; error?: string }
const DISMISSED = "sarissio-download-dismissed"

/** One line that follows a download wherever you are, and offers the switch when it is done. */
export function DownloadLine({ status, apply }: { status: Status; apply: (changes: Partial<Settings>, title: string) => void }) {
  const [download, setDownload] = useState<State>({ file: null })
  const [dismissed, setDismissed] = useState(() => localStorage.getItem(DISMISSED) ?? "")
  // Asked often while something is arriving, now and then otherwise, to notice one started elsewhere.
  const running = download.state === "running"
  useEffect(() => {
    const follow = () => void remote<State>("hub", { do: "state" }).then((r) => r.error || setDownload(r))
    follow()
    const timer = setInterval(follow, running ? 4000 : 30000)
    return () => clearInterval(timer)
  }, [running])

  const file = download.file
  if (!file) return null
  const name = file.replace(/\.rad$/, "")
  const done = download.bytes ? Math.min(100, Math.round((100 * (download.got ?? 0)) / download.bytes)) : 0
  const got = status.models.find((m) => m.file === file)
  // A decision model goes beside the model that writes, never in its place.
  const decides = got?.task === "decision"
  const inUse = file === (decides ? status.settings.second : status.settings.model)
  const ready = download.state === "ok" && file !== dismissed && !inUse && !!got
  if (!running && !ready) return null
  return (
    <div className="flex items-center gap-3 px-5 py-2.5 b-b text-[12.5px]" style={{ background: "var(--bg-canvas)" }} role="status">
      {running ? (
        <span className="flex-1 min-w-0"><b>Downloading {name}</b> <span style={{ color: "var(--ink-mut)" }}>{done}%</span><Meter share={done} /></span>
      ) : (
        <>
          <span className="flex-1 min-w-0"><b>{name} is ready</b> <span style={{ color: "var(--ink-mut)" }}>{status.nvidia_only && !status.sglang ? AMD_ONLY : `${decides ? "Adding it" : "Switching"} restarts the engine.`}</span></span>
          <button className="btn btn-sm" onClick={() => { localStorage.setItem(DISMISSED, file); setDismissed(file) }}>Not now</button>
          {!(status.nvidia_only && !status.sglang) && <button className="btn btn-sm btn-primary" onClick={() => (decides ? apply({ second: file }, `Add ${name} to the mix?`) : apply({ model: file }, `Switch to ${name}?`))}>{decides ? "Add to mix" : "Switch to it"}</button>}
        </>
      )}
    </div>
  )
}
