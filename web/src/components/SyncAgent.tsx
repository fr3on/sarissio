import { useEffect, useState, type ReactNode } from "react"
import { Code } from "@/components/Code"
import { call, type Session } from "@/lib/api"

const LABEL: Record<string, string> = { "sarissio-macos-arm64": "Download for Mac", "sarissio-linux-x86_64": "Linux" }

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

  const step = (n: number, title: string, side?: ReactNode, body?: ReactNode) => (
    <div className="py-3 first:pt-0">
      <div className="flex items-center justify-between gap-3 flex-wrap">
        <div className="flex items-center gap-2.5 text-[13px] font-medium">
          <span className="w-[20px] h-[20px] rounded-full grid place-items-center mono text-[10.5px] font-semibold" style={{ background: "var(--ink)", color: "var(--bg-canvas)" }}>{n}</span>
          {title}
        </div>
        <div className="flex items-center gap-2 flex-wrap">{side}</div>
      </div>
      {body && <div className="mt-2 flex flex-col gap-1.5">{body}</div>}
    </div>
  )
  const note = (text: string, warn?: boolean) => <div className="text-[11.5px]" style={{ color: warn ? "var(--warn)" : "var(--ink-mut)" }}>{text}</div>

  return (
    <div className="flex flex-col divide-y text-[12.5px]">
      {step(1, "Get the program",
        session.downloads.length ? session.downloads.map((d) => <a key={d} className={`btn btn-sm ${d === name ? "btn-primary" : ""}`} href={`/download/${d}`} download>{LABEL[d] ?? d}</a>)
          : <span style={{ color: "var(--warn)" }}>No download is available from here yet.</span>)}
      {step(2, "Make a sync key",
        !key && <button className="btn btn-sm" onClick={make}>Make sync key</button>,
        key && <><Code text={key} />{note("Shown once. A new key stops the old one.", true)}</>)}
      {step(3, "Run this once", undefined, <>
        <Code text={`${prepare}\n./${name} sync --server http://${host} --install`} />
        {note("Paste the key when it asks. It then runs in the background from login on. Leave out --install to watch it in the terminal instead.")}
      </>)}
      {error && <div role="alert" className="pt-3" style={{ color: "var(--err)" }}>{error}</div>}
    </div>
  )
}
