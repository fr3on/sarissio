import { useEffect, useState } from "react"
import { Code } from "@/components/Code"
import { call, type Session } from "@/lib/api"

/** Let an agent search the chats kept on this server, over the network, with a key of its own. */
export function HistoryTools() {
  const [session, setSession] = useState<Session | null>(null)
  const [on, setOn] = useState(false)
  const [key, setKey] = useState("")
  const [web, setWeb] = useState(false)
  const [error, setError] = useState("")
  useEffect(() => {
    void call<Session>("session").then((s) => !s.error && setSession(s))
    void call<{ on: boolean }>("history-key").then((r) => r.error || setOn(r.on))
  }, [])
  if (!session) return null

  const base = session.server ? location.origin : `http://${session.ssh.split("@").pop() || "<server>"}:25600`
  const config = JSON.stringify({ mcp: { servers: { sarissio: { type: "remote", url: `${base}/mcp${web ? "?web=1" : ""}`, oauth: false, codemode: false, headers: { Authorization: `Bearer ${key}` } } } } }, null, 2)

  async function change(todo: "new" | "remove") {
    setError("")
    const r = await call<{ key?: string }>("history-key", { do: todo })
    if (r.error) return setError(r.error)
    setKey(r.key ?? "")
    setOn(todo === "new")
  }

  return (
    <div className="flex flex-col gap-3 text-[12.5px]">
      <div style={{ color: "var(--ink-sec)" }}>opencode can search past chats kept here. It needs only an address and a key.</div>
      <div className="flex items-center gap-2 flex-wrap">
        <button className="btn btn-sm" onClick={() => change("new")}>{on ? "Make a new key" : "Make a key"}</button>
        {on && <button className="btn btn-sm" onClick={() => change("remove")}>Turn off</button>}
        <span style={{ color: on ? "var(--ok)" : "var(--ink-mut)" }}>{on ? "On" : "Off"}</span>
      </div>
      {key && (
        <>
          <label className="flex items-start gap-2 cursor-pointer">
            <input type="checkbox" checked={web} onChange={(e) => setWeb(e.target.checked)} />
            <span>Also search errors on Stack Overflow and GitHub. A cleaned line of the error leaves your network.</span>
          </label>
          <div>Add this to opencode.json</div>
          <Code text={config} />
          <div className="text-[11.5px]" style={{ color: "var(--warn)" }}>The key is shown once. A new key stops the old one.</div>
        </>
      )}
      {error && <div role="alert" style={{ color: "var(--err)" }}>{error}</div>}
      <div className="text-[11.5px]" style={{ color: "var(--ink-mut)" }}>Anyone with the key can read your chats. {base.startsWith("https:") ? "" : "It travels over your network without encryption."}</div>
    </div>
  )
}
