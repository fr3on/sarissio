import { Mark } from "@/components/Mark"
import { useState, type FormEvent } from "react"
import { Code } from "@/components/Code"
import { call, type Session } from "@/lib/api"

/** Create the account, or sign in to it. */
export function AccountForm({ session, onDone }: { session: Session; onDone: () => void }) {
  const make = !session.has_account
  const [name, setName] = useState("")
  const [password, setPassword] = useState("")
  const [again, setAgain] = useState("")
  const [code, setCode] = useState("")
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (make && password !== again) return setError("The two passwords differ.")
    setBusy(true)
    const r = await call(make ? "setup" : "login", { name, password, code })
    setBusy(false)
    if (r.error) return setError(r.error)
    onDone()
  }

  const field = (label: string, value: string, set: (v: string) => void, type: string, auto: string) => (
    <label className="flex flex-col gap-1.5 text-[12.5px] font-medium">
      {label}
      <input type={type} value={value} onChange={(e) => (setError(""), set(e.target.value))} autoComplete={auto} required className="h-[36px] w-full" />
    </label>
  )

  return (
    <form onSubmit={submit} className="flex flex-col gap-4 max-w-[380px]">
      {field("Username", name, setName, "text", "username")}
      {field("Password", password, setPassword, "password", make ? "new-password" : "current-password")}
      {make && field("Password again", again, setAgain, "password", "new-password")}
      {make && (
        <>
          {field("Setup code", code, setCode, "text", "off")}
          <div className="flex flex-col gap-1.5">
            <p className="text-[12px] m-0" style={{ color: "var(--ink-mut)" }}>Only someone on the server can read it. Run this there:</p>
            <Code text={`cat ${session.code_file}`} />
          </div>
        </>
      )}
      {error && <div role="alert" className="text-[12.5px]" style={{ color: "var(--err)" }}>{error}</div>}
      <button className="btn btn-primary self-start" disabled={busy}>{busy ? "Working…" : make ? "Create account" : "Sign in"}</button>
      {location.protocol === "http:" && !["localhost", "127.0.0.1"].includes(location.hostname) && (
        <p className="text-[11.5px] m-0" style={{ color: "var(--warn)" }}>This connection is not encrypted: use it only on a network you trust.</p>
      )}
    </form>
  )
}

export function Logo() {
  return (
    <div className="flex items-center gap-2.5">
      <Mark size={22} />
      <span className="font-semibold text-[16px] tracking-[-0.025em]">Sarissio</span>
    </div>
  )
}
