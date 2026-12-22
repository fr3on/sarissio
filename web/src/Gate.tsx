import { useCallback, useEffect, useState } from "react"
import App from "./App"
import { call, type Session } from "@/lib/api"
import { Login } from "@/views/Login"
import { Onboarding } from "@/views/Onboarding"

/** Who may see the app: sign in first, or create the first account. */
export function Gate({ name }: { name: string }) {
  const [session, setSession] = useState<(Session & { error?: string }) | null>(null)
  const load = useCallback(async () => setSession(await call<Session>("session")), [])
  useEffect(() => {
    load()
    addEventListener("signed-out", load)
    return () => removeEventListener("signed-out", load)
  }, [load])

  // The app sets the theme itself; the pages before it follow the system or the saved choice.
  useEffect(() => {
    const saved = localStorage.getItem("theme")
    const dark = saved === "dark" || (saved !== "light" && matchMedia("(prefers-color-scheme: dark)").matches)
    document.documentElement.dataset.theme = dark ? "dark" : "light"
  }, [])

  if (!session) return null
  if (session.error) return <div className="p-8 text-[13px]">{session.error}</div>
  // Nothing of the app is even mounted without a session.
  if (session.signed_in) return <App name={name} session={session} reloadSession={load} />
  if (session.has_account) return <Login session={session} onDone={load} />
  return <Onboarding session={session} onAccount={() => (history.replaceState(null, "", "/setup/model"), load())} />
}
