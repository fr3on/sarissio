import { useState, type FormEvent } from "react"
import { Logo } from "@/components/AccountForm"
import { call, copyText, type Session } from "@/lib/api"

// Heights and strengths of the bars in the artwork, from the middle outwards.
const BARS = [[160, 1], [96, 0.7], [128, 0.86], [116, 0.62], [144, 0.78], [100, 0.5], [132, 0.62], [80, 0.38], [112, 0.46], [64, 0.28], [92, 0.34], [52, 0.2], [68, 0.24], [36, 0.16]] as const

function Artwork() {
  return (
    <svg viewBox="0 0 520 220" className="w-full h-auto block" aria-hidden="true">
      <rect x="0.5" y="0.5" width="519" height="219" rx="14" fill="var(--bg-canvas)" stroke="var(--line)" />
      <path d="M0 110H520M260 0V220" stroke="var(--line)" strokeDasharray="3 5" />
      <g fill="var(--ink)">
        {BARS.flatMap(([h, o], i) => (i ? [-1, 1] : [1]).map((side) => <rect key={`${i}${side}`} x={258.5 + side * i * 16} y={110 - h / 2} width="3" height={h} rx="1.5" opacity={o} className="art-bar" style={{ animationDelay: `${i * 0.11 - 3}s` }} />))}
      </g>
      {[[20, 20], [500, 20], [20, 200], [500, 200]].map(([x, y]) => <circle key={`${x}${y}`} cx={x} cy={y} r="2" fill="var(--ink-mut)" opacity="0.5" />)}
    </svg>
  )
}

export function Login({ session, onDone }: { session: Session; onDone: () => void }) {
  // On your own computer it is run from the repository folder.
  const reset = `${session.server ? "~/.local/bin/sarissio" : "target/release/sarissio"} reset-account`
  const [name, setName] = useState("")
  const [password, setPassword] = useState("")
  const [shown, setShown] = useState(false)
  const [remember, setRemember] = useState(true)
  const [forgot, setForgot] = useState(false)
  const [copied, setCopied] = useState(false)
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)
  const [dark, setDark] = useState(() => document.documentElement.dataset.theme === "dark")
  const local = ["localhost", "127.0.0.1"].includes(location.hostname)
  const open = location.protocol === "http:" && !local

  function theme() {
    const next = dark ? "light" : "dark"
    document.documentElement.dataset.theme = next
    localStorage.setItem("theme", next)
    setDark(!dark)
  }

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (!name.trim()) return setError("Enter your username.")
    if (!password) return setError("Enter your password.")
    setBusy(true)
    const r = await call("login", { name, password, remember })
    setBusy(false)
    if (r.error) return setError(r.error)
    onDone()
  }

  return (
    <div className="min-h-screen grid grid-cols-1 lg:grid-cols-12" style={{ background: "var(--bg-canvas)" }}>
      <aside className="hidden lg:flex lg:col-span-6 xl:col-span-7 flex-col justify-between p-10 xl:p-14 b-r"
        style={{ backgroundColor: "var(--bg-subtle)", backgroundImage: "linear-gradient(to right, var(--line) 1px, transparent 1px), linear-gradient(to bottom, var(--line) 1px, transparent 1px)", backgroundSize: "40px 40px" }}>
        <Logo />
        <div className="w-full max-w-[520px] mx-auto my-8 flex flex-col gap-9">
          <Artwork />
          <div>
            <h2 className="text-[30px] xl:text-[34px] font-semibold tracking-[-0.032em] leading-[1.14] m-0">Local inference server<br />for coding agents.</h2>
            <p className="text-[14px] mt-3 mb-0 leading-relaxed max-w-[44ch]" style={{ color: "var(--ink-sec)" }}>Private, self-hosted model serving for opencode, Claude Code, Cursor and Aider.</p>
          </div>
          <div className="grid grid-cols-3 gap-6 pt-6 b-t">
            {[["Local-first", "Weights stay on host"], ["Shared context", "One pool for all agents"], ["Drop-in API", "OpenAI & Anthropic"]].map(([title, text]) => (
              <div key={title}><div className="text-[12px] font-semibold">{title}</div><div className="text-[11.5px] mt-0.5" style={{ color: "var(--ink-mut)" }}>{text}</div></div>
            ))}
          </div>
        </div>
        <div aria-hidden="true" />
      </aside>

      <main className="lg:col-span-6 xl:col-span-5 flex flex-col justify-between p-6 sm:p-10 min-h-screen">
        <div className="flex items-center justify-between lg:justify-end gap-4">
          <span className="lg:hidden"><Logo /></span>
          <button className="btn btn-sm" type="button" onClick={theme} aria-label="Toggle light or dark theme">{dark ? "Light" : "Dark"}</button>
        </div>

        <div className="w-full max-w-[360px] mx-auto py-10">
          <h1 className="text-[24px] font-semibold tracking-[-0.03em] m-0">Sign in</h1>
          <p className="text-[13px] mt-1.5 mb-0" style={{ color: "var(--ink-mut)" }}>Enter your username and password to open the server console.</p>
          {error && <div role="alert" className="mt-5 px-3 py-2 rounded-[6px] text-[12px]" style={{ background: "var(--err-soft)", color: "var(--err)" }}>{error}</div>}

          <form onSubmit={submit} noValidate className="mt-6 flex flex-col gap-4">
            <label className="flex flex-col gap-1.5 text-[12px] font-medium">
              Username
              <input type="text" autoComplete="username" autoFocus value={name} onChange={(e) => (setError(""), setName(e.target.value))} className="h-[38px] w-full" />
            </label>
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between gap-2">
                <label htmlFor="password" className="text-[12px] font-medium">Password</label>
                <button type="button" className="text-[11.5px] bg-transparent border-0 p-0 cursor-pointer hover:underline" style={{ color: "var(--ink-mut)" }} onClick={() => setForgot(!forgot)}>Forgot password?</button>
              </div>
              <div className="relative">
                <input id="password" type={shown ? "text" : "password"} autoComplete="current-password" value={password} onChange={(e) => (setError(""), setPassword(e.target.value))} className="h-[38px] w-full pr-14" />
                <button type="button" className="absolute right-2 top-0 h-[38px] bg-transparent border-0 cursor-pointer text-[11.5px]" style={{ color: "var(--ink-mut)" }} aria-pressed={shown} onClick={() => setShown(!shown)}>{shown ? "Hide" : "Show"}</button>
              </div>
            </div>
            {forgot && (
              <div className="rounded-[6px] b-all p-3 text-[11.5px]" style={{ background: "var(--bg-subtle)", color: "var(--ink-sec)" }}>
                On the machine that runs this app, remove the account, restart the app and create it again. Chats are kept.
                <div className="mt-2 flex items-center justify-between gap-2">
                  <code className="mono text-[11px] break-all">{reset}</code>
                  <button type="button" className="text-[11px] font-medium bg-transparent border-0 p-0 cursor-pointer hover:underline shrink-0" style={{ color: "var(--accent)" }} onClick={() => copyText(reset).then(() => setCopied(true), () => {})}>{copied ? "Copied" : "Copy"}</button>
                </div>
              </div>
            )}
            <label className="flex items-center gap-2 text-[12px] cursor-pointer select-none" style={{ color: "var(--ink-sec)" }}>
              <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
              Keep me signed in on this browser
            </label>
            <button type="submit" className="btn btn-primary w-full justify-center mt-1 h-[38px]" disabled={busy}>{busy ? "Signing in…" : "Sign in"}</button>
          </form>
          <p className="mt-6 mb-0 text-center text-[11.5px]" style={{ color: open ? "var(--warn)" : "var(--ink-mut)" }}>
            {open ? "This connection is not encrypted: use it only on a network you trust." : "Runs on this computer."}
          </p>
        </div>

        <div className="flex items-center justify-between gap-4 mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>
          <span>Sarissio Studio</span>
          <span>{location.host}</span>
        </div>
      </main>
    </div>
  )
}
