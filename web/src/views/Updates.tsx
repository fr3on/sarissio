import { useCallback, useEffect, useState, type ReactNode } from "react"
import { Markdown } from "@/components/Markdown"
import { Group, Mono, Row } from "@/components/Panel"
import { remote, type Status } from "@/lib/studio"
import { minutes, progress, type State } from "@/lib/update"
import { Engines } from "./Engines"

type Found = { behind: number; latest?: string; changes: string[]; blocked: string | null; error?: string }

type Changes = { sarissio: { tag: string; date: string; lines: string[] }[] | null; radiance: { installed: string; newer: string[]; link: string | null } | null; sglang?: { tag: string; date: string; lines: string[] }[] | null; error?: string }

/** Release notes name pull requests and comparisons by bare address: give each a short link. */
const linked = (lines: string[]) => lines.join("\n")
  .replace(/(?<!\()https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/pull\/(\d+)/g, "[#$1]($&)")
  .replace(/(?<!\()https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/(?:commits|compare)\/[^\s)]+/g, "[see the commits]($&)")

const WATCHED = "update-watched"
const KIND = "update-kind"
const warn = { color: "var(--warn)" }
const muted = { color: "var(--ink-mut)" }

/** The Engine page: the engine and its updates, then its settings, then Sarissio's own updates. */
export function Updates({ status, children }: { status: Status; children?: ReactNode }) {
  const [state, setState] = useState<State | null>(null)
  const [found, setFound] = useState<Found | null>(null)
  const [busy, setBusy] = useState<"check" | "start" | "engine" | "">("")
  const [engine, setEngine] = useState<Found | null>(null)
  const [engineError, setEngineError] = useState("")
  const [engineAsking, setEngineAsking] = useState(false)
  const [error, setError] = useState("")
  const [asking, setAsking] = useState(false)
  /** An update was seen running from this tab, so its result is news, also after a reload. */
  const [watched, setWatched] = useState(() => sessionStorage.getItem(WATCHED) === "1")
  const watch = () => {
    sessionStorage.setItem(WATCHED, "1")
    setWatched(true)
  }
  const [unread, setUnread] = useState("")

  const [changes, setChanges] = useState<Changes | null>(null)
  const [reading, setReading] = useState(false)

  async function readChanges() {
    if (changes && !changes.error) return
    setReading(true)
    setChanges(await remote<Changes>("update", { do: "changes" }))
    setReading(false)
  }

  const load = useCallback(async () => {
    const r = await remote<State>("update", { do: "state" })
    // While the web app restarts there is no answer: keep what was known and ask again.
    setUnread(r.error ?? "")
    if (r.error) return
    setState(r)
    if (r.running) {
      sessionStorage.setItem(WATCHED, "1")
      setWatched(true)
    }
  }, [])

  const running = !!state?.running
  useEffect(() => {
    void load()
    if (!running) return
    const timer = setInterval(load, 3000)
    return () => clearInterval(timer)
  }, [load, running])

  async function check() {
    setBusy("check")
    setError("")
    const r = await remote<Found>("update", { do: "check" })
    setFound(r.error ? null : r)
    setError(r.error ?? "")
    setBusy("")
  }

  async function start() {
    setBusy("start")
    sessionStorage.removeItem(KIND)
    setAsking(false)
    const r = await remote<{ error?: string }>("update", { do: "run" })
    setError(r.error ?? "")
    if (!r.error) {
      setFound(null)
      watch()
      await load()
    }
    setBusy("")
  }

  async function checkEngine() {
    setBusy("engine")
    setEngineError("")
    const r = await remote<Found>("update", { do: "engine-check" })
    setEngine(r.error ? null : r)
    setEngineError(r.error ?? "")
    setBusy("")
  }

  async function startEngine() {
    setBusy("engine")
    setEngineAsking(false)
    const r = await remote<{ error?: string }>("update", { do: "engine-run" })
    setEngineError(r.error ?? "")
    if (!r.error) {
      setEngine(null)
      sessionStorage.setItem(KIND, "engine")
      watch()
      await load()
    }
    setBusy("")
  }

  const name = status.sglang ? "SGLang" : "Radiance"
  const engineReady = !!engine && engine.behind > 0 && !engine.blocked
  const ofEngine = sessionStorage.getItem(KIND) === "engine"
  const build = running && ofEngine && state ? progress(state) : null
  const ready = !!found && found.behind > 0 && !found.blocked
  const result = watched && !running ? state?.last : null

  const available = !!engine && engine.behind > 0
  const updateRow = (
    <>
      <div className="px-5 py-4 flex items-center justify-between gap-3 flex-wrap" style={available ? { background: "var(--bg-subtle)" } : undefined}>
        <div role="status" className="min-w-[180px] flex-1">
          <div className="text-[13px] font-medium" style={engineError || engine?.blocked ? warn : undefined}>
            {running && ofEngine ? status.sglang ? "Installing the new version" : "Building the new version"
              : engineError || (engine ? engine.blocked ?? (engine.behind ? `${name} ${engine.latest} is available` : `${name} is up to date`) : `${name} updates`)}
          </div>
          <div className="text-[12px] mt-0.5" style={muted}>
            {running && ofEngine ? "The model keeps answering until it is ready." : `The version in use is kept.${state?.lastBuild ? ` The last build here took ${minutes(state.lastBuild)}.` : ""}`}
          </div>
        </div>
        <span className="flex items-center gap-2 flex-wrap">
          <button className="btn btn-sm" disabled={running || busy !== "" || !state} onClick={checkEngine}>{busy === "engine" ? "Working…" : "Check for updates"}</button>
          {engineReady && !running && (engineAsking
            ? <><button className="btn btn-sm" onClick={() => setEngineAsking(false)}>Cancel</button><button className="btn btn-sm btn-primary" onClick={startEngine}>{status.sglang ? "Install and switch" : "Build and switch"}</button></>
            : <button className="btn btn-sm btn-primary" disabled={busy !== ""} onClick={() => setEngineAsking(true)}>Update engine</button>)}
        </span>
      </div>
        {build && (
          <div className="px-5 py-4">
            <div className="flex justify-between gap-3 text-[11.5px]" style={muted}>
              <span>Build step {build.done} of {build.total}</span>
              <span>{build.left}</span>
            </div>
            <div className="h-[3px] rounded-full overflow-hidden mt-2" style={{ background: "var(--bg-hover)" }}><div className="h-full rounded-full" style={{ width: `${(build.done / build.total) * 100}%`, background: "var(--accent)" }} /></div>
          </div>
        )}
        {engineAsking && <Row title="Before you update" help={status.sglang ? "This downloads several GB from PyPI into a new folder on this server. The model then restarts, so agents wait while it loads. If it does not answer, the previous version comes back." : "This runs Radiance's build scripts on this server. The engine then restarts, so agents wait while the model loads. If the new version does not answer, the previous one comes back."}><Mono>{engine?.latest}</Mono></Row>}
      <Changed name={name} reading={reading} read={readChanges}>
        {changes?.error ? <span style={warn}>{changes.error}</span> : changes && (status.sglang
          ? changes.sglang ? <Releases name="SGLang" list={changes.sglang} /> : <span style={warn}>Could not be read.</span>
          : !changes.radiance ? <span style={warn}>Could not be read.</span>
          : !changes.radiance.newer.length ? <span style={muted}>Nothing newer than {changes.radiance.installed}.</span>
          : <span className="flex items-center gap-3 flex-wrap"><Mono>{changes.radiance.newer.join(", ")}</Mono>{changes.radiance.link && <a className="underline" href={changes.radiance.link} target="_blank" rel="noreferrer">See what changed</a>}</span>)}
      </Changed>
    </>
  )

  return (
    <>
      {/* A server with no engine yet counts as external, and this is where one is installed. */}
      <Engines started={() => { sessionStorage.setItem(KIND, "engine"); watch(); void load() }}>{status.external ? null : updateRow}</Engines>
      {running || result ? (

        <Group title={running ? "Installing" : result === "ok" ? "Updated" : "The update failed"}
          help={result === "failed" ? "The previous version is still in place. The log says why." : undefined}
          footer={result === "ok" && !ofEngine ? <><span style={muted}>Reload to use the new page.</span><button className="btn btn-sm btn-primary" onClick={() => { sessionStorage.removeItem(WATCHED); location.reload() }}>Reload</button></> : undefined}>
          <pre className="m-0 p-5 mono text-[11px] leading-[1.7] overflow-x-auto" style={{ color: "var(--ink-sec)" }}>{state?.log.join("\n") || "Starting…"}</pre>
        </Group>
      ) : null}
      {children}
      <Group title="Sarissio" help={state?.channel === "git" ? "This app and the gateway: new commits from the branch they were installed from." : "This app and the gateway."}
        footer={<>
          <span role="status" style={error || (!state && unread) || found?.blocked ? warn : muted}>
            {running && !ofEngine ? "Updating. The app restarts on the way and asks you to sign in again."
              : error || (!state && unread) || (found ? found.blocked ?? (found.behind ? (found.latest ? `${found.latest} is available.` : `${found.behind} new change${found.behind === 1 ? "" : "s"}.`) : "Up to date.") : "Checking changes nothing.")}
          </span>
          <span className="flex items-center gap-2 flex-wrap">
            <button className="btn btn-sm" disabled={running || busy !== "" || !state} onClick={check}>{busy === "check" ? "Checking…" : "Check for updates"}</button>
            {ready && !running && (asking
              ? <><button className="btn btn-sm" onClick={() => setAsking(false)}>Cancel</button><button className="btn btn-sm btn-primary" onClick={start}>Restart and update</button></>
              : <button className="btn btn-sm btn-primary" disabled={busy !== ""} onClick={() => setAsking(true)}>Update</button>)}
          </span>
        </>}>
        <Row title="Installed version"><Mono>{/^[0-9a-f]{7,40}$/.test(state?.version ?? "") && state?.app && `${state.app} · `}{/^[0-9a-f]{7,40}$/.test(state?.version ?? "") ? <a className="underline underline-offset-4" href={`https://github.com/fr3on/sarissio/commit/${state!.version}`} target="_blank" rel="noopener noreferrer">{state!.version}</a> : state?.version || "unknown"}</Mono></Row>
        {asking && <Row title="Before you update" help="The gateway and this app restart, so agents lose their connection for a moment and you sign in again. If the new version does not answer, the previous one is put back."><Mono>{found?.latest ?? `${found?.behind} to install`}</Mono></Row>}
        {!!found?.changes.length && (
          <div className="px-5 py-4">
            <ul className="m-0 p-0 list-none mono text-[11.5px] leading-[1.8]">{found.changes.map((c) => <li key={c}>{c}</li>)}</ul>
          </div>
        )}
        <Changed name="Sarissio" reading={reading} read={readChanges}>
          {changes?.error ? <span style={warn}>{changes.error}</span> : changes && (changes.sarissio ? <Releases name="Sarissio" list={changes.sarissio} /> : <span style={warn}>Could not be read.</span>)}
        </Changed>
      </Group>

    </>
  )
}

/** Release notes, read when first opened. */
function Changed({ name, reading, read, children }: { name: string; reading: boolean; read: () => void; children: ReactNode }) {
  return (
    <details onToggle={(e) => e.currentTarget.open && read()}>
      <summary className="px-5 py-3 cursor-pointer text-[12px]" style={{ color: "var(--ink-sec)" }}>What changed in {name}</summary>
      <div className="px-5 pb-4 text-[12px]">{reading ? <span style={muted}>Reading…</span> : children}</div>
    </details>
  )
}

function Releases({ name, list }: { name: string; list: { tag: string; date: string; lines: string[] }[] }) {
  return list.map((r) => (
    <details key={r.tag} className="py-1.5">
      <summary className="cursor-pointer text-[12.5px]">{name} <span className="mono">{r.tag}</span> <span style={muted}>{r.date}</span></summary>
      <div className="mt-2 text-[12px] break-words"><Markdown text={linked(r.lines)} /></div>
    </details>
  ))
}
