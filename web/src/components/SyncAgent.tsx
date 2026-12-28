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
  // The server gives out its own program, so it is for the server's kind of processor.
  const linux = session.downloads.find((d) => d.startsWith("sarissio-linux-")) ?? "sarissio-linux-x86_64"
  const arch = linux.slice("sarissio-linux-".length)
  const name = os === "macos" ? "SarissioSync.dmg" : linux
  const there = session.downloads.includes(name)
  // The app on your computer cannot tell; its server is then taken to speak plain HTTP.
  const secure = session.server && location.protocol === "https:"
  const address = `${secure ? "https" : "http"}://${host}`
  const run = `~/.local/bin/sarissio-sync sync --server ${address}`
  // The shell reads all of it as one line, so pasting it cannot feed the next line to the key prompt.
  // The key is typed once, is not shown, and stays out of the shell's history and the process list.
  const command = [
    // Pasted on a Mac by mistake, it should say so and not fetch a program that cannot run there.
    `{ [ "$(uname -sm)" = "Linux ${arch}" ] || { echo 'This command is for Linux (${arch}). On a Mac, download Sarissio Sync.'; false; }; }`,
    `mkdir -p ~/.local/bin`,
    `printf 'Sync key: ' && read -rs K && echo`,
    `printf 'Authorization: Bearer %s\\n' "$K" | curl -fsS${secure ? " --cacert ~/Downloads/sarissio-ca.pem" : ""} -H @- -o ~/.local/bin/sarissio-sync ${address}/download/${linux}`,
    `chmod +x ~/.local/bin/sarissio-sync`,
    `printf '%s\\n' "$K" | ${run} --new-key`,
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
      <div className="flex gap-2 pb-3">
        {(["macos", "linux"] as const).map((o) => <button key={o} className={`btn btn-sm ${o === os ? "btn-primary" : ""}`} aria-pressed={o === os} onClick={() => setOs(o)}>{o === "macos" ? "Mac" : "Linux"}</button>)}
      </div>
      {step(1, "Make a sync key",
        !key && <button className="btn btn-sm" onClick={make}>Make sync key</button>,
        key && <><Code text={key} />{note("Shown once. A new key stops the old one.", true)}</>)}
      {!there ? <div className="pt-3">{note(`This server has no ${os === "macos" ? "Mac app" : "Linux program"} to give out.`, true)}</div>
        : os === "macos" ? <>
          {step(2, "Get the app", <a className="btn btn-sm btn-primary" href={`/download/${name}`} download>Download Sarissio Sync</a>,
            note("For Apple silicon. Open the download and drag Sarissio Sync onto Applications."))}
          {step(3, "Open it and connect", undefined, <>
            <Code text={address} />
            {secure && note("First press Get certificate under Settings, Network on that Mac, so the file is in Downloads.")}
            {note("Click the Sarissio mark in the menu bar, enter this address and your key, and press Connect.")}
          </>)}
        </> : step(2, "Paste this in a terminal", undefined, <>
          <Code text={command} />
          {note("It asks for the key, then shows sync running. Ctrl+C stops it.")}
          {secure && note("First press Get certificate under Settings, Network on that computer, so the file is in Downloads.")}
          <Code text={`${run} --install`} />
          {note("Run this to keep it running in the background from login.")}
        </>)}
      {error && <div role="alert" className="pt-3" style={{ color: "var(--err)" }}>{error}</div>}
    </div>
  )
}
