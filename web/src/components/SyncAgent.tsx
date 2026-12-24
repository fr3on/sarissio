import { useEffect, useState } from "react"
import { Code } from "@/components/Code"
import { call, type Session } from "@/lib/api"

const LABEL: Record<string, string> = { "sarissio-macos-arm64": "Download for Mac (Apple silicon)", "sarissio-linux-x86_64": "Download for Linux (x86_64)" }

/** Get the sync program and run it on the computer that has the chats. */
export function SyncAgent() {
  const [session, setSession] = useState<Session | null>(null)
  const [key, setKey] = useState("")
  const [error, setError] = useState("")
  useEffect(() => void call<Session>("session").then((s) => !s.error && setSession(s)), [])
  if (!session) return null

  // The program talks to the app on the server, also when this page is the one on your computer.
  const host = session.server ? location.host : `${session.ssh.split("@").pop() || "<server>"}:25600`
  const mac = /Mac/.test(navigator.userAgent)
  const name = session.downloads.find((d) => d.includes(mac ? "macos" : "linux")) ?? session.downloads[0] ?? "sarissio-macos-arm64"
  const prepare = name.includes("macos") ? `cd ~/Downloads\nchmod +x ${name}\nxattr -d com.apple.quarantine ${name}` : `cd ~/Downloads\nchmod +x ${name}`

  async function make() {
    const r = await call<{ key: string }>("sync-key")
    if (r.error) return setError(r.error)
    setKey(r.key)
  }

  return (
    <div className="flex flex-col gap-3 text-[12.5px]">
      <div className="flex items-center gap-2 flex-wrap">
        {session.downloads.map((d) => <a key={d} className={`btn btn-sm ${d === name ? "btn-primary" : ""}`} href={`/download/${d}`} download>{LABEL[d] ?? d}</a>)}
        {!session.downloads.length && <span style={{ color: "var(--warn)" }}>No download is available from here yet.</span>}
      </div>
      <div>1. Make it runnable</div>
      <Code text={prepare} />
      <div>2. Make a sync key</div>
      {key ? (
        <>
          <Code text={key} />
          <div className="text-[11.5px]" style={{ color: "var(--warn)" }}>Shown once. A new key stops the old one.</div>
        </>
      ) : (
        <button className="btn btn-sm self-start" onClick={make}>Make sync key</button>
      )}
      <div>3. Run it, paste the key when it asks, and leave it running</div>
      <Code text={`./${name} sync --server http://${host}`} />
      <div>Or run it in the background from login on, with no terminal left open</div>
      <Code text={`./${name} sync --server http://${host} --install`} />
      {error && <div role="alert" style={{ color: "var(--err)" }}>{error}</div>}
      <div className="text-[11.5px]" style={{ color: "var(--ink-mut)" }}>The key is saved on that computer. Chats travel over your network without encryption, with keys removed by pattern. Then switch on the projects you want here: all are off at first.</div>
    </div>
  )
}
