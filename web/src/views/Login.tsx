import { useState, type FormEvent } from "react"
import { Logo } from "@/components/AccountForm"
import { call, copyText, type Session } from "@/lib/api"
import "./login.css"

function Circuit() {
  return (
    <svg className="panel-circuit" viewBox="0 0 820 900" preserveAspectRatio="xMidYMid slice" fill="none" aria-hidden="true">
      {/* Base architectural PCB traces */}
      <path d="M470 0v140h130v90h220" stroke="var(--line-strong)" strokeWidth="1"/>
      <path d="M590 0v90h90v180h140" stroke="var(--accent)" strokeOpacity="0.22" strokeWidth="1"/>
      <path d="M530 230h-70v110h90v95h270" stroke="var(--line-strong)" strokeWidth="1"/>
      <path d="M420 900v-130h140v-110h110v-110h150" stroke="var(--line-strong)" strokeWidth="1"/>
      <path d="M560 660h-110v-120h85v-105" stroke="var(--accent)" strokeOpacity="0.20" strokeWidth="1"/>
      <path d="M270 900v-62h150" stroke="var(--line)" strokeWidth="1"/>
      <path d="M680 270h65v165" stroke="var(--line)" strokeWidth="1"/>
  
      {/* Traveling cobalt signal pulses */}
      <path className="sig-pulse" d="M590 0v90h90v180h140" stroke="var(--accent)" strokeOpacity="0.75" strokeWidth="1.5"/>
      <path className="sig-pulse slow" d="M420 900v-130h140v-110h110v-110h150" stroke="var(--accent)" strokeOpacity="0.65" strokeWidth="1.4"/>
      <path className="sig-pulse mid" d="M530 230h-70v110h90v95h270" stroke="var(--accent)" strokeOpacity="0.55" strokeWidth="1.3"/>
  
      {/* Registration vias */}
      <circle cx="600" cy="230" r="4" fill="var(--bg-subtle)" stroke="var(--accent)" strokeOpacity="0.55" strokeWidth="1.2"/>
      <circle cx="680" cy="270" r="4" fill="var(--bg-subtle)" stroke="var(--line-strong)" strokeWidth="1.2"/>
      <circle cx="550" cy="435" r="3.5" fill="var(--accent)" fillOpacity="0.45"/>
      <circle cx="460" cy="340" r="3.5" fill="var(--bg-subtle)" stroke="var(--line-strong)" strokeWidth="1.2"/>
      <circle cx="560" cy="660" r="4" fill="var(--bg-subtle)" stroke="var(--accent)" strokeOpacity="0.5" strokeWidth="1.2"/>
      <circle cx="450" cy="540" r="3" fill="var(--accent)" fillOpacity="0.35"/>
      <circle cx="670" cy="550" r="3.5" fill="var(--bg-subtle)" stroke="var(--line-strong)" strokeWidth="1.2"/>
      <circle cx="420" cy="770" r="3" fill="var(--line-strong)"/>
    </svg>
  )
}

const ICON = { viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", strokeLinecap: "round", strokeLinejoin: "round" } as const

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
  const open = location.protocol === "http:" && !["localhost", "127.0.0.1"].includes(location.hostname)

  function theme() {
    const next = dark ? "light" : "dark"
    document.documentElement.dataset.theme = next
    localStorage.setItem("theme", next)
    setDark(!dark)
  }

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (!name.trim()) return setError("Enter your username or email.")
    if (!password) return setError("Enter your password.")
    setBusy(true)
    const r = await call("login", { name, password, remember })
    setBusy(false)
    if (r.error) return setError(r.error)
    onDone()
  }

  const muted = { color: "var(--ink-mut)" }
  const keep = (
    <label className="flex items-center gap-2 text-[12px] cursor-pointer select-none" style={{ color: "var(--ink-sec)" }}>
      <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
      <span>Keep me signed in on this browser</span>
    </label>
  )

  return (
    <div className="min-h-screen grid grid-cols-1 lg:grid-cols-12" style={{ background: "var(--bg-canvas)" }}>
      <aside className="hidden lg:flex lg:col-span-6 xl:col-span-7 flex-col justify-between p-10 xl:p-14 b-r brand-panel relative overflow-hidden">
        <div className="panel-dots" aria-hidden="true" />
        <Circuit />
        <div className="relative z-10"><Logo /></div>

        <div className="relative z-10 w-full max-w-[540px] my-10">
          <div className="mono text-[10.5px] tracking-[0.12em] uppercase mb-5" style={{ color: "var(--accent)" }}>Self-hosted inference engine</div>
          <h2 className="text-[48px] xl:text-[58px] font-semibold tracking-[-0.042em] leading-[1.03] m-0">Local.<br />Fast. <span style={muted}>Private.</span></h2>
          <p className="text-[15px] mt-5 mb-0 leading-[1.6] max-w-[42ch]" style={{ color: "var(--ink-sec)" }}>Built specifically for long-context coding agents with shared KV prefix caching and multi-GPU routing.</p>
          <div className="stack-strip">
            <span className="stack-item">
              <svg {...ICON} strokeWidth="2"><rect x="4" y="4" width="16" height="16" rx="2" /><rect x="9" y="9" width="6" height="6" /><path d="M9 1v3M15 1v3M9 20v3M15 20v3M20 9h3M20 14h3M1 9h3M1 14h3" /></svg>
              AMD (ROCm) or NVIDIA (CUDA)
            </span>
            <span className="stack-sep" aria-hidden="true">·</span>
            <span className="stack-item">
              <svg {...ICON} strokeWidth="2"><polyline points="16 18 22 12 16 6" /><polyline points="8 6 2 12 8 18" /></svg>
              OpenAI &amp; Anthropic API
            </span>
          </div>
          <div className="mono text-[11px] mt-3" style={muted}>Works with Claude Code · OpenCode · Aider · Continue</div>
        </div>

        <div className="relative z-10 w-full max-w-[560px]">
          <div className="grid grid-cols-3 gap-6 xl:gap-8 pt-6 b-t">
            {[["5.9×", "Faster 202k cold start", "Radiance vs. llama.cpp, one R9700"], ["1", "Shared context pool", "for all your agents"], ["0", "Prompts sent to a cloud", "the model runs here"]].map(([value, label, sub]) => (
              <div key={label}><div className="metric-val">{value}</div><div className="metric-lbl">{label}</div><div className="metric-sub">{sub}</div></div>
            ))}
          </div>
        </div>
      </aside>

      <main className="lg:col-span-6 xl:col-span-5 flex flex-col justify-between p-6 sm:p-10 min-h-screen">
        <div className="flex items-center justify-between lg:justify-end gap-4">
          <span className="lg:hidden"><Logo /></span>
          <button className="lg-btn icon" type="button" onClick={theme} aria-label="Toggle light or dark theme">
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5">
              {dark ? <><circle cx="8" cy="8" r="3" /><path d="M8 1.5v1.6M8 12.9v1.6M1.5 8h1.6M12.9 8h1.6M3.4 3.4l1.1 1.1M11.5 11.5l1.1 1.1M12.6 3.4l-1.1 1.1M4.5 11.5l-1.1 1.1" /></> : <path d="M13.2 9.6A5.6 5.6 0 0 1 6.4 2.8a5.8 5.8 0 1 0 6.8 6.8z" />}
            </svg>
          </button>
        </div>

        <div className="w-full max-w-[360px] mx-auto py-10">
          <h1 className="text-[24px] font-semibold tracking-[-0.03em] m-0">Sign in</h1>
          <p className="text-[13px] mt-1.5 mb-0" style={muted}>Enter your operator credentials to access the server console.</p>
          {error && <div role="alert" className="mt-5 px-3 py-2 rounded-[6px] text-[12px]" style={{ background: "var(--err-soft)", color: "var(--err)" }}>{error}</div>}

          <form onSubmit={submit} noValidate className="mt-6 flex flex-col gap-4">
            <div className="flex flex-col gap-1.5">
              <label htmlFor="username" className="text-[12px] font-medium">Username or email</label>
              <input id="username" type="text" autoComplete="username" autoFocus className="lg-field" value={name} onChange={(e) => (setError(""), setName(e.target.value))} />
            </div>
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between gap-2">
                <label htmlFor="password" className="text-[12px] font-medium">Password</label>
                <button type="button" className="lg-link" style={muted} aria-expanded={forgot} onClick={() => setForgot(!forgot)}>Forgot password?</button>
              </div>
              <div className="relative">
                <input id="password" type={shown ? "text" : "password"} autoComplete="current-password" className="lg-field pr-10" placeholder="Enter password" value={password} onChange={(e) => (setError(""), setPassword(e.target.value))} />
                <button type="button" className="absolute right-0 top-0 h-[38px] w-[38px] inline-flex items-center justify-center bg-transparent border-0 cursor-pointer" style={muted} aria-label={shown ? "Hide password" : "Show password"} onClick={() => setShown(!shown)}>
                  <svg {...ICON} width="15" height="15" strokeWidth="1.6">
                    {shown ? <><path d="M3 3l18 18" /><path d="M10.6 10.6a2 2 0 0 0 2.8 2.8" /><path d="M9.9 5.2A10.7 10.7 0 0 1 12 5c6.4 0 10 7 10 7a17.5 17.5 0 0 1-3.2 4.3" /><path d="M6.6 6.6C3.9 8.4 2 12 2 12s3.6 7 10 7c1.6 0 3-.4 4.2-1" /></> : <><path d="M2 12s3.6-6.5 10-6.5S22 12 22 12s-3.6 6.5-10 6.5S2 12 2 12Z" /><circle cx="12" cy="12" r="3" /></>}
                  </svg>
                </button>
              </div>
            </div>
            {forgot && (
              <div className="rounded-[6px] b-all p-3 text-[11.5px]" style={{ background: "var(--bg-subtle)", color: "var(--ink-sec)" }}>
                On the machine that runs this app, remove the account, restart the app and create it again. Chats are kept.
                <div className="mt-2 flex items-center justify-between gap-2">
                  <code className="mono text-[11px] break-all" style={{ color: "var(--ink)" }}>{reset}</code>
                  <button type="button" className="lg-link font-medium shrink-0" style={{ color: "var(--accent)" }} onClick={() => copyText(reset).then(() => setCopied(true), () => {})}>{copied ? "Copied" : "Copy"}</button>
                </div>
              </div>
            )}
            {keep}
            <button type="submit" className="lg-btn primary mt-1" disabled={busy}>{busy ? "Signing in…" : "Sign in"}</button>
          </form>

          <p className="mt-6 mb-0 text-center text-[11.5px]" style={{ color: open ? "var(--warn)" : "var(--ink-mut)" }}>
            {open ? "This connection is not encrypted: use it only on a network you trust." : "Runs on your own server · Your password is checked there, not in a cloud."}
          </p>
        </div>

        <div className="flex items-center justify-between gap-4 mono text-[10.5px]" style={muted}>
          <span>Sarissio Studio</span>
          <span className="inline-flex items-center gap-1.5"><span className="w-1.5 h-1.5 rounded-full" style={{ background: "var(--ok)" }} />{location.host}</span>
        </div>
      </main>
    </div>
  )
}
