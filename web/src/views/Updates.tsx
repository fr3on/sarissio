import { useCallback, useEffect, useState } from "react"
import { Markdown } from "@/components/Markdown"
import { Group, Mono, Row } from "@/components/Panel"
import { remote, type Status } from "@/lib/studio"

type State = { version: string; engine: string | null; channel: "git" | "release"; running: boolean; last: "ok" | "failed" | null; seconds?: number | null; lastBuild?: number | null; log: string[]; error?: string }
type Found = { behind: number; latest?: string; changes: string[]; blocked: string | null; error?: string }

type Changes = { sarissio: { tag: string; date: string; lines: string[] }[] | null; radiance: { installed: string; newer: string[]; link: string | null } | null; error?: string }

/** Release notes name pull requests and comparisons by bare address: give each a short link. */
const linked = (lines: string[]) => lines.join("\n")
  .replace(/(?<!\()https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/pull\/(\d+)/g, "[#$1]($&)")
  .replace(/(?<!\()https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/(?:commits|compare)\/[^\s)]+/g, "[see the commits]($&)")

const WATCHED = "update-watched"
const KIND = "update-kind"
const warn = { color: "var(--warn)" }
const muted = { color: "var(--ink-mut)" }

const minutes = (seconds: number) => seconds < 90 ? "about a minute" : `about ${Math.round(seconds / 60)} min`

/** Where the build stands, from the last `[done/total]` line, and what is left at this server's pace. */
function progress(state: State) {
  const found = [...state.log.join("\n").matchAll(/^\[(\d+)\/(\d+)\]/gm)].pop()
  if (!found) return null
  const done = Number(found[1]), total = Number(found[2])
  const left = done < total && state.seconds && done > 20 ? `${minutes(state.seconds * (total - done) / done)} left` : ""
  return { done, total, left }
}

export function Updates({ status }: { status: Status }) {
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

  const engineReady = !!engine && engine.behind > 0 && !engine.blocked
  const ofEngine = sessionStorage.getItem(KIND) === "engine"
  const build = running && ofEngine && state ? progress(state) : null
  const ready = !!found && found.behind > 0 && !found.blocked
  const result = watched && !running ? state?.last : null

  return (
    <>
      <Group title="Software update" help={state?.channel === "git" ? "New commits from the branch this server was installed from." : "New releases of Sarissio."}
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
        <Row title="Installed version"><Mono>{state?.version || "unknown"}</Mono></Row>
        {asking && <Row title="Before you update" help="The gateway and this app restart, so agents lose their connection for a moment and you sign in again. If the new version does not answer, the previous one is put back."><Mono>{found?.latest ?? `${found?.behind} to install`}</Mono></Row>}
        {!!found?.changes.length && (
          <div className="px-5 py-4">
            <ul className="m-0 p-0 list-none mono text-[11.5px] leading-[1.8]">{found.changes.map((c) => <li key={c}>{c}</li>)}</ul>
          </div>
        )}
      </Group>

      <Group title="Engine update" help="New releases of Radiance. The build in use is kept."
        footer={<>
          <span role="status" style={engineError || engine?.blocked ? warn : muted}>
            {running && ofEngine ? "Updating the engine. It keeps answering while the new version builds."
              : engineError || (engine ? engine.blocked ?? (engine.behind ? `${engine.latest} is available.` : "Up to date.") : "Checking changes nothing.")}
          </span>
          <span className="flex items-center gap-2 flex-wrap">
            <button className="btn btn-sm" disabled={running || busy !== "" || !state} onClick={checkEngine}>{busy === "engine" ? "Working…" : "Check for updates"}</button>
            {engineReady && !running && (engineAsking
              ? <><button className="btn btn-sm" onClick={() => setEngineAsking(false)}>Cancel</button><button className="btn btn-sm btn-primary" onClick={startEngine}>Build and switch</button></>
              : <button className="btn btn-sm btn-primary" disabled={busy !== ""} onClick={() => setEngineAsking(true)}>Update</button>)}
          </span>
        </>}>
        <Row title="Radiance"><Mono>{state?.engine ?? status.engine?.version ?? "unknown"}</Mono></Row>
        {build && (
          <div className="px-5 py-4">
            <div className="flex justify-between gap-3 text-[11.5px]" style={muted}>
              <span>Build step {build.done} of {build.total}</span>
              <span>{build.left}</span>
            </div>
            <div className="h-[3px] rounded-full overflow-hidden mt-2" style={{ background: "var(--bg-hover)" }}><div className="h-full rounded-full" style={{ width: `${(build.done / build.total) * 100}%`, background: "var(--accent)" }} /></div>
          </div>
        )}
        {!!state?.lastBuild && <Row title="Last build on this server"><Mono>{minutes(state.lastBuild)}</Mono></Row>}
        {engineAsking && <Row title="Before you update" help="This runs Radiance's build scripts on this server. The engine then restarts, so agents wait while the model loads. If the new version does not answer, the previous one comes back."><Mono>{engine?.latest}</Mono></Row>}
      </Group>

      <Group title="Change logs" help="What each release brought."
        footer={<>
          <span role="status" style={changes?.error ? warn : muted}>{changes?.error ?? "Read from GitHub and from Radiance's repository."}</span>
          <button className="btn btn-sm" disabled={reading} onClick={readChanges}>{reading ? "Reading…" : "Show change logs"}</button>
        </>}>
        {changes && !changes.error && <>
          <Row title="Radiance" help={changes.radiance ? "Its releases come without notes." : undefined}>
            {!changes.radiance ? <span style={warn}>Could not be read.</span>
              : !changes.radiance.newer.length ? <span style={muted}>Nothing newer than {changes.radiance.installed}.</span>
              : <span className="flex items-center gap-3 flex-wrap justify-end">
                  <Mono>{changes.radiance.newer.join(", ")}</Mono>
                  {changes.radiance.link && <a className="underline" href={changes.radiance.link} target="_blank" rel="noreferrer">See what changed</a>}
                </span>}
          </Row>
          {changes.sarissio ? changes.sarissio.map((r) => (
            <details key={r.tag} className="px-5 py-3">
              <summary className="cursor-pointer text-[12.5px]">Sarissio <span className="mono">{r.tag}</span> <span style={muted}>{r.date}</span></summary>
              <div className="mt-2 text-[12px] break-words"><Markdown text={linked(r.lines)} /></div>
            </details>
          )) : <Row title="Sarissio"><span style={warn}>Could not be read.</span></Row>}
        </>}
      </Group>

      {(running || result) && (
        <Group title={running ? "Installing" : result === "ok" ? "Updated" : "The update failed"}
          help={result === "failed" ? "The previous version is still in place. The log says why." : undefined}
          footer={result === "ok" && !ofEngine ? <><span style={muted}>Reload to use the new page.</span><button className="btn btn-sm btn-primary" onClick={() => { sessionStorage.removeItem(WATCHED); location.reload() }}>Reload</button></> : undefined}>
          <pre className="m-0 p-5 mono text-[11px] leading-[1.7] overflow-x-auto" style={{ color: "var(--ink-sec)" }}>{state?.log.join("\n") || "Starting…"}</pre>
        </Group>
      )}
    </>
  )
}
