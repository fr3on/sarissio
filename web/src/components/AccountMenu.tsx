import { ChevronDown, LogOut } from "lucide-react"
import { useEffect, useState } from "react"
import type { Session } from "@/lib/api"

const item = "block w-full px-3 py-1.5 text-left text-[12px] row-hover border-0 bg-transparent cursor-pointer"

/** Who is signed in, with the way to settings, setup and out. */
export function AccountMenu({ session, onSignOut, dark, toggleTheme }: { session: Session; onSignOut: () => void; dark: boolean; toggleTheme: () => void }) {
  const [open, setOpen] = useState(false)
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
    <div className="relative">
      <button className="btn px-2.5 gap-2" aria-haspopup="menu" aria-expanded={open} onClick={(e) => (e.stopPropagation(), setOpen(!open))}>
        <span className="inline-flex items-center justify-center w-[20px] h-[20px] rounded-full text-[10.5px] font-semibold" style={{ background: "var(--bg-hover)", border: "1px solid var(--line-strong)" }}>{name.charAt(0).toUpperCase()}</span>
        <span className="hidden sm:inline text-[12px] font-medium max-w-[110px] truncate">{name}</span>
        <ChevronDown size={11} style={{ color: "var(--ink-mut)" }} />
      </button>
      {open && (
        <div role="menu" className="absolute right-0 top-[38px] w-[220px] rounded-[8px] b-all py-1 z-50" style={{ background: "var(--bg-canvas)", boxShadow: "0 12px 32px rgba(0,0,0,0.16)" }}>
          <div className="px-3 py-2 b-b flex items-center justify-between gap-2">
            <span className="text-[12.5px] font-semibold truncate">{name}</span>
            <span className="mono text-[10px] px-1.5 py-[1px] rounded" style={{ background: "var(--bg-hover)", color: "var(--ink-sec)" }}>Admin</span>
          </div>
          <a role="menuitem" className={item} href="/settings">Settings</a>
          <a role="menuitem" className={item} href="/setup">Setup wizard</a>
          <button role="menuitem" className={`${item} phone-only`} onClick={toggleTheme}>{dark ? "Light theme" : "Dark theme"}</button>
          <div className="my-1 b-t" />
          <button role="menuitem" className={`${item} font-medium !flex items-center justify-between`} style={{ color: "var(--err)" }} onClick={onSignOut}>
            Log out<LogOut size={13} />
          </button>
        </div>
      )}
    </div>
  )
}
