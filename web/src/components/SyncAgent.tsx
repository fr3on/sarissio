import { useEffect, useState, type ReactNode } from "react"
import { Code } from "@/components/Code"
import { call, type Session } from "@/lib/api"

/** Get the sync program and run it on the computer that has the chats. */
export function SyncAgent() {
  const [session, setSession] = useState<Session | null>(null)
  const [key, setKey] = useState("")
  const [error, setError] = useState("")
  const [os, setOs] = useState<"macos" | "linux">(/Mac/.test(navigator.userAgent) ? "macos" : "linux")
  useEffect(() => void call<Session>("session").then((s) => !s.error && setSession(s)), [])
  if (!session) return null

  // The program talks to the app on the server, also when this page is the one on your computer.
  const host = session.server ? location.host : `${session.ssh.split("@").pop() || "<server>"}:25600`
  const name = os === "macos" ? "sarissio-macos-arm64" : "sarissio-linux-x86_64"
  const there = session.downloads.includes(name)
  // The shell reads all of it as one line, so pasting it cannot feed the next line to the key prompt. The key is typed once, is not
  // shown, and stays out of the shell's history and the process list.
  const command = [
    `cd "$(mktemp -d)"`,
    `printf 'Sync key: ' && read -rs K && echo`,
    `printf 'Authorization: Bearer %s\\n' "$K" | curl -fsS -H @- -o sarissio http://${host}/download/${name}`,
    `chmod +x sarissio`,
    `printf '%s\\n' "$K" | ./sarissio sync --server http://${host} --new-key --install`,
  ].join(" && \\\n") + "; unset K"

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
      {step(1, "Make a sync key",
        !key && <button className="btn btn-sm" onClick={make}>Make sync key</button>,
        key && <><Code text={key} />{note("Shown once. A new key stops the old one.", true)}</>)}
      {step(2, "Paste this in a terminal",
        (["macos", "linux"] as const).map((o) => <button key={o} className={`btn btn-sm ${o === os ? "btn-primary" : ""}`} aria-pressed={o === os} onClick={() => setOs(o)}>{o === "macos" ? "Mac" : "Linux"}</button>),
        there ? <>
          <Code text={command} />
          {note("It asks for the key, gets the program and runs it in the background from login on. To remove it: ~/.local/share/sarissio/sarissio-sync sync --uninstall")}
          <a className="text-[11.5px] underline self-start" style={{ color: "var(--ink-mut)" }} href={`/download/${name}`} download>Or download the program by itself</a>
        </> : note(`This server has no ${os === "macos" ? "Mac (Apple silicon)" : "Linux (x86_64)"} program to give out.`, true))}
      {error && <div role="alert" className="pt-3" style={{ color: "var(--err)" }}>{error}</div>}
    </div>
  )
}
