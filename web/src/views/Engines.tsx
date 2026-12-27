import { useCallback, useEffect, useState, type ReactNode } from "react"
import { Group, Row } from "@/components/Panel"
import { remote } from "@/lib/studio"
import type { State } from "@/lib/update"

type Engine = { id: string; name: string; installed: boolean; version: string | null; inUse: boolean; canInstall: boolean; canUse: boolean; canRemove: boolean; note: string | null }
type Said = { error?: string; busy?: number; restored?: boolean }
type Ask = { id: string; what: "install" | "use" | "remove" }

const muted = { color: "var(--ink-mut)" }

const ASKS = {
  install: ["Install", "This downloads the newest SGLang from PyPI, several GB, into a folder of its own. What runs now keeps running."],
  use: ["Switch", "The model restarts with this engine, so agents wait a few minutes. If it cannot answer, what ran before comes back."],
  remove: ["Remove", "This deletes the SGLang that Sarissio installed. One installed by hand stays."],
}

/** Which model servers this machine can run, and which one it does. */
export function Engines({ children, started }: { children?: ReactNode; started: () => void }) {
  const [engines, setEngines] = useState<Engine[] | null>(null)
  const [update, setUpdate] = useState<State | null>(null)
  const [ask, setAsk] = useState<Ask | null>(null)
  const [working, setWorking] = useState<Ask["what"] | "">("")
  const [said, setSaid] = useState("")

  const load = useCallback(async () => {
    const [list, state] = await Promise.all([
      remote<{ engines: Engine[]; error?: string }>("engines", { do: "list" }),
      remote<State>("update", { do: "state" }),
    ])
    if (list.error) setSaid(list.error)
    else setEngines(list.engines)
    if (!state.error) setUpdate(state)
  }, [])

  const installing = !!update?.running
  useEffect(() => {
    void load()
    if (!installing) return
    const timer = setInterval(load, 3000)
    return () => clearInterval(timer)
  }, [load, installing])

  async function go({ id, what }: Ask) {
    setAsk(null)
    setSaid("")
    setWorking(what)
    const r = await remote<Said>("engines", { do: what, engine: id })
    setSaid(r.error ?? (r.busy ? "The model is answering a request. Try again after." : r.restored ? "The model could not answer with that engine, so what ran before is back." : ""))
    await load()
    if (what === "install" && !r.error) started()
    setWorking("")
  }

  const cards: Record<string, string> = { radiance: "AMD", sglang: "NVIDIA" }
  const help = (e: Engine) => e.note ?? (e.installed ? `${e.version ? `Version ${e.version}` : "Installed"}` : "Not installed")
  const locked = installing || working !== ""

  return (
    <>
      <Group title="Engine" help="The model server behind Sarissio. One runs at a time.">
        {!engines && <Row title="Reading…"><span /></Row>}
        <div className="grid gap-3 px-5 py-4 sm:grid-cols-2">
          {engines?.map((e) => (
            <div key={e.id} className="rounded-[10px] px-4 py-3 flex flex-col gap-1" style={{ border: `${e.inUse ? 2 : 1}px solid ${e.inUse ? "var(--ink)" : "var(--line)"}`, background: e.inUse || e.canUse || e.canInstall ? undefined : "var(--bg-subtle)" }}>
              <div className="flex items-center justify-between gap-2">
                <span className="text-[14px] font-semibold">{e.name}</span>
                <span className="mono text-[10px] px-1.5 py-[1px] rounded-full" style={e.inUse ? { color: "var(--ok)", background: "var(--ok-soft)" } : { ...muted, background: "var(--bg-hover)" }}>{e.inUse ? "in use" : `for ${cards[e.id]} cards`}</span>
              </div>
              <div className="text-[12px]" style={muted}>{help(e)}</div>
              <div className="flex items-center gap-2 flex-wrap empty:hidden">
                {ask?.id === e.id ? (
                  <>
                    <button className="btn btn-sm" onClick={() => setAsk(null)}>Cancel</button>
                    <button className={`btn btn-sm ${ask.what === "remove" ? "btn-danger" : "btn-primary"}`} onClick={() => go(ask)}>{ASKS[ask.what][0]}</button>
                  </>
                ) : (
                  <>
                    {e.canUse && <button className="btn btn-sm btn-primary" disabled={locked} onClick={() => setAsk({ id: e.id, what: "use" })}>Use this engine</button>}
                    {e.canInstall && <button className="btn btn-sm" disabled={locked} onClick={() => setAsk({ id: e.id, what: "install" })}>Install engine</button>}
                    {e.canRemove && <button className="btn btn-sm btn-danger" disabled={locked} onClick={() => setAsk({ id: e.id, what: "remove" })}>Remove</button>}
                  </>
                )}
              </div>
            </div>
          ))}
        </div>
        {installing && <div role="status" className="px-5 py-3 text-[12px]" style={muted}>Installing. This takes several minutes, and carries on if you leave this page.</div>}
        {ask && <div className="px-5 py-4 text-[12px]" style={muted}>{ASKS[ask.what][1]}</div>}
        {(said || working === "use") && <div role="status" className="px-5 py-3 text-[12px]" style={{ color: "var(--warn)" }}>{working === "use" ? "Switching the engine. This takes a few minutes; leave the server on." : said}</div>}
        {children}
      </Group>
      {update?.last === "failed" && said && (
        <Group title="The last install failed">
          <pre className="m-0 p-5 mono text-[11px] leading-[1.7] overflow-x-auto" style={{ color: "var(--ink-sec)" }}>{update.log.join("\n")}</pre>
        </Group>
      )}
    </>
  )
}
