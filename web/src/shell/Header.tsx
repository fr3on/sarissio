import { Moon, Play, RotateCw, Square, Sun } from "lucide-react"
import { AccountMenu } from "@/components/AccountMenu"
import { Mark } from "@/components/Mark"
import { call, type Session } from "@/lib/api"
import { UpdatesBell } from "@/shell/UpdatesBell"
import { PAGES, type Page } from "@/shell/pages"
import type { State } from "@/shell/state"

type Props = {
  name: string
  page: Page
  arg: string
  now: State
  canStart: boolean
  external: boolean
  dark: boolean
  toggleTheme: () => void
  home: () => void
  start: () => void
  confirm: (verb: "stop" | "restart") => void
  session: Session
  reloadSession: () => void
}

export function Header({ name, page, arg, now, canStart, external, dark, toggleTheme, home, start, confirm, session, reloadSession }: Props) {
  return (
      <header className="h-[56px] px-5 b-b flex items-center justify-between gap-4 shrink-0" style={{ background: "var(--bg-canvas)" }}>
        <div className="flex items-center gap-3.5 min-w-0">
          <button className="flex items-center gap-2.5 shrink-0 border-0 bg-transparent p-0" style={{ color: "var(--ink)" }} onClick={home}>
            <Mark />
            <span className="font-semibold text-[15px] tracking-[-0.025em]">{name}</span>
            <span className={`dot desk-only ${now.key === "starting" ? "pulse" : ""}`} style={{ width: 6, height: 6, background: now.tone }} title={now.text} />
            <span className="sr-only" role="status">{now.text}</span>
          </button>
          <nav aria-label="Breadcrumb" className="hidden sm:flex items-center gap-2 min-w-0 text-[13px]">
            <span style={{ color: "var(--line-strong)" }}>/</span>
            {page === "projects" && arg ? (
              <>
                <a href="/projects" className="hover:underline" style={{ color: "var(--ink-mut)" }}>Projects</a>
                <span style={{ color: "var(--line-strong)" }}>/</span>
                <span className="font-medium truncate">{arg}</span>
              </>
            ) : page === "models" && arg ? (
              <>
                <a href="/models" className="hover:underline" style={{ color: "var(--ink-mut)" }}>Models</a>
                <span style={{ color: "var(--line-strong)" }}>/</span>
                <span className="font-medium truncate mono text-[12px]">{arg}</span>
              </>
            ) : (
              <span className="font-medium truncate" style={{ color: "var(--ink-sec)" }}>{PAGES.find(([id]) => id === page)?.[1]}</span>
            )}
          </nav>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          <span className="phone-only mob-state" aria-hidden><span className={`dot ${now.key === "starting" ? "pulse" : ""}`} style={{ width: 7, height: 7, background: now.tone }} />{now.text}</span>
          {canStart && <button className="btn btn-primary" onClick={start}><Play size={11} fill="currentColor" />Start</button>}
          {!external && (now.key === "running" || now.key === "starting" || now.key === "nogateway") && (
            <>
              <button id="btn-restart" className="btn desk-only" disabled={now.key === "starting"} onClick={() => confirm("restart")}><RotateCw size={12} /><span className="hidden sm:inline">Restart</span></button>
              <button id="btn-stop" className="btn desk-only" onClick={() => confirm("stop")}><Square size={10} fill="currentColor" /><span className="hidden sm:inline">Stop</span></button>
            </>
          )}
          <button className="btn desk-only w-[32px] p-0" aria-label="Toggle theme" onClick={toggleTheme}>{dark ? <Sun size={14} /> : <Moon size={14} />}</button>
          <UpdatesBell />
          <span className="h-4 w-px hidden sm:inline-block" style={{ background: "var(--line)" }} />
          <AccountMenu session={session} dark={dark} toggleTheme={toggleTheme} onSignOut={async () => (await call('logout'), reloadSession())} />
        </div>
      </header>
  )
}
