import { useCallback, useEffect, useState } from "react"
import { Group, Mono, Row } from "@/components/Panel"
import { remote, type Status } from "@/lib/studio"

type State = { version: string; source: boolean; running: boolean; last: "ok" | "failed" | null; log: string[]; error?: string }
type Found = { behind: number; changes: string[]; blocked: string | null; error?: string }

const WATCHED = "update-watched"
const warn = { color: "var(--warn)" }
const muted = { color: "var(--ink-mut)" }

export function Updates({ status }: { status: Status }) {
  const [state, setState] = useState<State | null>(null)
  const [found, setFound] = useState<Found | null>(null)
  const [busy, setBusy] = useState<"check" | "start" | "">("")
  const [error, setError] = useState("")
  const [asking, setAsking] = useState(false)
  /** An update was seen running from this tab, so its result is news, also after a reload. */
  const [watched, setWatched] = useState(() => sessionStorage.getItem(WATCHED) === "1")
  const watch = () => {
    sessionStorage.setItem(WATCHED, "1")
    setWatched(true)
  }
  const [unread, setUnread] = useState("")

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

  const ready = !!found && found.behind > 0 && !found.blocked
  const result = watched && !running ? state?.last : null

  return (
    <>
      <Group title="Software update" help="New commits from the branch this server was installed from."
        footer={<>
          <span role="status" style={error || (!state && unread) || found?.blocked ? warn : muted}>
            {running ? "Updating. The app restarts on the way and asks you to sign in again."
              : error || (!state && unread) || (found ? found.blocked ?? (found.behind ? `${found.behind} new change${found.behind === 1 ? "" : "s"}.` : "Up to date.") : "Checking changes nothing.")}
          </span>
          <span className="flex items-center gap-2 flex-wrap">
            <button className="btn btn-sm" disabled={running || busy !== "" || !state?.source} onClick={check}>{busy === "check" ? "Checking…" : "Check for updates"}</button>
            {ready && !running && (asking
              ? <><button className="btn btn-sm" onClick={() => setAsking(false)}>Cancel</button><button className="btn btn-sm btn-primary" onClick={start}>Restart and update</button></>
              : <button className="btn btn-sm btn-primary" disabled={busy !== ""} onClick={() => setAsking(true)}>Update</button>)}
          </span>
        </>}>
        <Row title="Installed version"><Mono>{state?.version || "unknown"}</Mono></Row>
        <Row title="Engine" help="Radiance is installed on its own; updates here leave it as it is."><Mono>{status.engine?.version ?? "not running"}</Mono></Row>
        {state && !state.source && <Row title="Updates are off" help="This server was installed from a copy, not from a git checkout. Clone the repository on the server and run install.sh there, or keep pushing new versions with deploy/push.sh."><Mono>no source</Mono></Row>}
        {asking && <Row title="Before you update" help="The gateway and this app restart, so agents lose their connection for a moment and you sign in again. If the new version does not answer, the previous one is put back."><Mono>{found?.behind} to install</Mono></Row>}
        {!!found?.changes.length && (
          <div className="px-5 py-4">
            <ul className="m-0 p-0 list-none mono text-[11.5px] leading-[1.8]">{found.changes.map((c) => <li key={c}>{c}</li>)}</ul>
          </div>
        )}
      </Group>

      {(running || result) && (
        <Group title={running ? "Installing" : result === "ok" ? "Updated" : "The update failed"}
          help={result === "failed" ? "The previous version is still in place. The log says why." : undefined}
          footer={result === "ok" ? <><span style={muted}>Reload to use the new page.</span><button className="btn btn-sm btn-primary" onClick={() => { sessionStorage.removeItem(WATCHED); location.reload() }}>Reload</button></> : undefined}>
          <pre className="m-0 p-5 mono text-[11px] leading-[1.7] overflow-x-auto" style={{ color: "var(--ink-sec)" }}>{state?.log.join("\n") || "Starting…"}</pre>
        </Group>
      )}
    </>
  )
}
