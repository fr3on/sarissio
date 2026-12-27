import "./account-menu.css"
import { ChevronDown, KeyRound, LogOut, Moon, Settings, User } from "lucide-react"
import { useEffect, useState } from "react"
import { call, type Session } from "@/lib/api"
import { remote } from "@/lib/studio"

/** Who is signed in, with the way to the profile, the keys, the theme and out. */
export function AccountMenu({ session, onSignOut, dark, toggleTheme }: { session: Session; onSignOut: () => void; dark: boolean; toggleTheme: () => void }) {
  const [open, setOpen] = useState(false)
  const [email, setEmail] = useState("")
  const [keys, setKeys] = useState<number | null>(null)
  // What the menu says about the account, read again each time it opens.
  useEffect(() => {
    if (!open) return
    call<{ email?: string }>("profile", { do: "get" }).then((r) => !r.error && setEmail(r.email ?? ""))
    remote<{ required?: boolean; entries?: unknown[] }>("keys", { do: "list" }).then((r) => !r.error && setKeys(r.required ? (r.entries?.length ?? 0) + 1 : 0))
  }, [open])
  useEffect(() => {
    if (!open) return
    const close = () => setOpen(false)
    const escape = (e: KeyboardEvent) => e.key === "Escape" && close()
    addEventListener("click", close)
    addEventListener("keydown", escape)
    return () => (removeEventListener("click", close), removeEventListener("keydown", escape))
  }, [open])

  const name = session.account ?? ""
  return (
    <div className="user-wrap">
      <button type="button" className="user-btn" aria-haspopup="menu" aria-expanded={open} onClick={(e) => (e.stopPropagation(), setOpen(!open))}>
        <span className="avatar">{name.charAt(0).toUpperCase()}</span>
        <span className="desk-only">{name}</span>
        <ChevronDown size={11} strokeWidth={2.2} style={{ opacity: 0.55 }} />
      </button>
      <div className={`user-menu ${open ? "open" : ""}`} role="menu" inert={!open}>
        <div className="um-head">
          <div className="um-name"><span>{name}</span><span className="um-role">Owner</span></div>
          <div className="um-sub">{email || `${name}@${location.hostname}`}</div>
        </div>
        <a className="um-item" role="menuitem" href="/profile"><span className="uml"><User />Profile &amp; account</span></a>
        <a className="um-item" role="menuitem" href="/profile#keys"><span className="uml"><KeyRound />API keys</span><span className="um-hint">{keys ?? ""}</span></a>
        {/* The side bar has Settings on a wide screen; a phone has no side bar. */}
        <a className="um-item wide-hidden" role="menuitem" href="/settings"><span className="uml"><Settings />Settings</span></a>
        <button type="button" className="um-item" role="menuitem" onClick={(e) => (e.stopPropagation(), toggleTheme())}><span className="uml"><Moon />Appearance</span><span className="um-hint">{dark ? "Dark" : "Light"}</span></button>
        <div className="um-sep" />
        <button type="button" className="um-item danger" role="menuitem" onClick={onSignOut}><span className="uml"><LogOut />Sign out</span></button>
      </div>
    </div>
  )
}
