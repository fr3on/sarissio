import { Mark } from "@/components/Mark"
import { useCallback, useEffect, useState, type ReactNode } from "react"
import { Activity, Box, List, Moon, Network, Play, RotateCw, Search as SearchIcon, Settings as Cog, Square, SquareTerminal, Sun } from "lucide-react"
import { Empty } from "@/components/bits"
import { Confirm, type Ask } from "@/components/Confirm"
import { useChats, nameOf, projectOf } from "@/lib/chats"
import { k } from "@/lib/format"
import { navigate, to, useRoute } from "@/lib/router"
import { remote, useStatus, type Settings as Values, type Status } from "@/lib/studio"
import { Logs } from "@/views/Logs"
import { Models } from "@/views/Models"
import { ModelDetail } from "@/views/ModelDetail"
import { Overview } from "@/views/Overview"
import { Pool } from "@/views/Pool"
import { Requests } from "@/views/Requests"
import { Search } from "@/views/Search"
import { Settings, type Section } from "@/views/Settings"
import { AccountMenu } from "@/components/AccountMenu"
import { Onboarding } from "@/views/Onboarding"
import { Jobs, type Job } from "@/components/Jobs"
import { call, copyText, type Session } from "@/lib/api"

const PAGES = [
  ["overview", "Overview", Activity],
  ["requests", "Requests", List],
  ["logs", "Logs", SquareTerminal],
  ["search", "Search", SearchIcon],
  ["pool", "Shared Pool", Network],
  ["models", "Models", Box],
  ["settings", "Settings", Cog],
] as const
type Page = (typeof PAGES)[number][0]
export type Theme = "light" | "dark" | "system"

/** What any page may ask of the app. */
export type Ui = {
  go: (page: Page) => void
  settings: (section: Section) => void
  restart: () => void
  openChat: (id: string) => void
  inspect: (title: string, data: object) => void
  copy: (text: string, note?: string) => void
  toast: (note: string) => void
  apply: (changes: Partial<Values>, title: string, done?: () => void, rehearse?: boolean) => void
  tone: string
  blocked: ReactNode | null
}

function stateOf(status: Status | null, error: string) {
  if (error || !status) return { key: "unknown", text: error ? "Unreachable" : "Connecting", tone: "var(--idle)" }
  const { engine, proxy } = status.services
  if (engine.state === "failed") return { key: "failed", text: "Failed", tone: "var(--err)" }
  if (engine.state === "activating" || engine.state === "deactivating" || (engine.state === "active" && !status.engine))
    return { key: "starting", text: engine.state === "deactivating" ? "Stopping" : "Starting", tone: "var(--warn)" }
  if (engine.state !== "active") return { key: "stopped", text: "Stopped", tone: "var(--idle)" }
  if (proxy.state !== "active") return { key: "noproxy", text: "Gateway stopped", tone: "var(--warn)" }
  return { key: "running", text: status.engine?.running ? "Running" : "Idle", tone: "var(--ok)" }
}

export default function App({ name, session, reloadSession }: { name: string; session: Session; reloadSession: () => void }) {
  const route = useRoute()
  // "/setup" is the wizard, over the settings page.
  // Until the first setup is finished, it is the only thing shown.
  const wizard = route.page === "setup" || !session.set_up
  const page: Page = wizard ? "settings" : (PAGES.find(([id]) => id === route.page)?.[0] ?? "overview")
  const setPage = (next: Page) => navigate(to(next))
  const [theme, setTheme] = useState<Theme>(() => (localStorage.getItem("theme") as Theme) || "system")
  const [dark, setDark] = useState(false)
  const [ask, setAsk] = useState<Ask | null>(null)
  const [toast, setToast] = useState("")
  const [banner, setBanner] = useState<{ bad: boolean; text: string } | null>(null)
  const [drawer, setDrawer] = useState<{ title: string; data: object } | null>(null)
  const [palette, setPalette] = useState<string | null>(null)
  const [jobs, setJobs] = useState<Job[]>([])
  const record = page === "search" ? route.arg : ""
  const project = (page === "pool" && route.arg) || "all"
  const setRecord = (id: string) => navigate(to("search", id))
  const setProject = (name: string) => navigate(to("pool", name === "all" ? "" : name))
  const { status, error, samples, reload } = useStatus()
  const chats = useChats(route.page === "pool" || route.page === "search")
  const now = stateOf(status, error)

  useEffect(() => {
    const query = matchMedia("(prefers-color-scheme: dark)")
    const set = () => {
      const on = theme === "dark" || (theme === "system" && query.matches)
      setDark(on)
      document.documentElement.dataset.theme = on ? "dark" : "light"
    }
    localStorage.setItem("theme", theme)
    set()
    query.addEventListener("change", set)
    return () => query.removeEventListener("change", set)
  }, [theme])

  useEffect(() => {
    document.title = `${PAGES.find(([id]) => id === page)![1]} · ${name}`
    setDrawer(null)
  }, [page, name])

  useEffect(() => {
    if (!toast) return
    const timer = setTimeout(() => setToast(""), 2500)
    return () => clearTimeout(timer)
  }, [toast])

  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault()
        setPalette((p) => (p === null ? "" : null))
      } else if (e.key === "Escape") {
        setPalette(null)
        setDrawer(null)
        if (session.set_up && location.pathname.startsWith("/setup")) navigate("/settings")
      } else if (!e.metaKey && !e.ctrlKey && /^[1-7]$/.test(e.key) && !(e.target as HTMLElement).closest("input,select,textarea")) navigate(to(PAGES[Number(e.key) - 1][0]))
    }
    addEventListener("keydown", keys)
    return () => removeEventListener("keydown", keys)
  }, [])

  const control = useCallback(async (verb: "start" | "stop" | "restart", force = false) => {
    setBanner(null)
    for (const service of verb === "stop" ? ["engine"] : ["engine", "proxy"]) {
      if (service === "proxy" && status?.services.proxy.state === "active") continue
      const r = await remote<{ busy?: number }>("control", { service, verb, force })
      if (r.error) return setBanner({ bad: true, text: r.error })
      if (r.busy)
        return setAsk({ title: `${r.busy} request(s) are running`, text: "Going on cuts them off.", yes: verb === "stop" ? "Stop anyway" : "Restart anyway", run: () => control(verb, true) })
    }
    reload()
  }, [status, reload])

  /** Queue a change: it is applied on its own while the app stays usable. */
  async function submit(changes: Partial<Values>, force = false, rehearse = false, done?: () => void) {
    const r = await call<{ jobs: Job[] }>("apply", { settings: changes, force, rehearse })
    if (r.error) return setBanner({ bad: true, text: r.error })
    setBanner(null)
    setJobs(r.jobs)
    done?.()
  }

  const pending = jobs.some((j) => j.state === "queued" || j.state === "running")
  useEffect(() => {
    let last = ""
    const load = async () => {
      const r = await call<{ jobs: Job[] }>("jobs")
      if (r.error) return
      setJobs(r.jobs)
      // What the server says changes when one ends.
      const ended = r.jobs.filter((j) => j.state !== "queued" && j.state !== "running").map((j) => j.id).join()
      if (last && ended !== last) reload()
      last = ended || " "
    }
    load()
    const timer = setInterval(load, pending ? 1500 : 10_000)
    return () => clearInterval(timer)
  }, [pending, reload])

  const confirm = (verb: "stop" | "restart") =>
    setAsk({ title: verb === "stop" ? "Stop the engine?" : "Restart the engine?", text: verb === "stop" ? "Agents cannot use the model until you start it again." : "Agents wait about a minute.", yes: verb === "stop" ? "Stop" : "Restart", run: () => control(verb) })

  const canStart = now.key === "stopped" || now.key === "failed" || now.key === "noproxy"
  const ui: Ui = {
    go: setPage,
    restart: () => confirm("restart"),
    settings: (s) => navigate(to("settings", s === "engine" ? "" : s)),
    openChat: setRecord,
    inspect: (title, data) => setDrawer({ title, data }),
    copy: (text, note = "Copied") => copyText(text).then(() => setToast(note), () => setToast("Could not copy")),
    toast: setToast,
    apply: (changes, title, done, rehearse = false) => {
      const gateway = ["threshold", "listen", "timeout", "auth"]
      const restarts = rehearse || Object.keys(changes).some((key) => !gateway.includes(key))
      const text = [
        rehearse ? "A rehearsal: the engine restarts, the change is treated as failed, and it restarts again with the old settings. Agents wait a few minutes." : restarts ? "The engine restarts: agents wait a minute or two. If it cannot answer afterwards, the old settings are put back." : "Only the gateway restarts, for a moment.",
        "listen" in changes || "auth" in changes ? "Your agents stop working until their address or key is updated to match." : "",
      ].join(" ")
      setAsk({ title, text, yes: "Apply", run: () => submit(changes, false, rehearse, done) })
    },
    tone: now.tone,
    blocked:
      now.key === "stopped" ? <Empty title="Server is stopped">Start the engine to load the model into GPU memory.<div><button className="btn btn-primary mt-4" onClick={() => control("start")}>Start Server</button></div></Empty>
      : now.key === "failed" ? <Empty title="Engine failed to start" tone="var(--err)">The logs say why.<div><button className="btn mt-4" onClick={() => setPage("logs")}>Open Logs</button></div></Empty>
      : now.key === "starting" ? <Empty title={`${now.text} the engine…`} tone="var(--warn)">This takes about a minute.</Empty>
      : null,
  }

  const commands = [
    ...PAGES.map(([id, label]) => ({ label, hint: "page", run: () => setPage(id) })),
    ...(canStart ? [{ label: "Start server", hint: "action", run: () => control("start") }] : [{ label: "Restart engine", hint: "action", run: () => confirm("restart") }, { label: "Stop engine", hint: "action", run: () => confirm("stop") }]),
    { label: "Copy server URL", hint: "action", run: () => status && ui.copy(`http://${status.address}/v1`) },
    ...chats.chats.map((c) => ({ label: nameOf(c), hint: projectOf(c), run: () => ui.openChat(c.id) })),
  ].filter((c) => `${c.label} ${c.hint}`.toLowerCase().includes((palette ?? "").toLowerCase())).slice(0, 12)
  const runCommand = (c: (typeof commands)[number]) => (setPalette(null), c.run())

  const projects = [...new Set(chats.chats.map(projectOf))].sort()
  const badge = (id: Page) => (id === "requests" && status?.proxy?.active.length ? <span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{status.proxy.active.length}</span> : null)
  const gpu = status?.gpu
  const used = status?.engine?.kv_tokens_total ? (100 * status.engine.kv_tokens_used) / status.engine.kv_tokens_total : 0

  return (
    <div className="flex flex-col h-screen overflow-hidden">
      <header className="h-[56px] px-5 b-b flex items-center justify-between gap-4 shrink-0" style={{ background: "var(--bg-canvas)" }}>
        <div className="flex items-center gap-3.5 min-w-0">
          <button className="flex items-center gap-2.5 shrink-0 border-0 bg-transparent p-0" style={{ color: "var(--ink)" }} onClick={() => setPage("overview")}>
            <Mark />
            <span className="font-semibold text-[15px] tracking-[-0.025em]">{name}</span>
            <span className={`dot ${now.key === "starting" ? "pulse" : ""}`} style={{ width: 6, height: 6, background: now.tone }} title={now.text} />
            <span className="sr-only" role="status">{now.text}</span>
          </button>
          <nav aria-label="Breadcrumb" className="hidden sm:flex items-center gap-2 min-w-0 text-[13px]">
            <span style={{ color: "var(--line-strong)" }}>/</span>
            {page === "models" && route.arg ? (
              <>
                <a href="/models" className="hover:underline" style={{ color: "var(--ink-mut)" }}>Models</a>
                <span style={{ color: "var(--line-strong)" }}>/</span>
                <span className="font-medium truncate mono text-[12px]">{route.arg}</span>
              </>
            ) : (
              <span className="font-medium truncate" style={{ color: "var(--ink-sec)" }}>{PAGES.find(([id]) => id === page)?.[1]}</span>
            )}
          </nav>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          {canStart && <button className="btn btn-primary" onClick={() => control("start")}><Play size={11} fill="currentColor" />Start</button>}
          {(now.key === "running" || now.key === "starting" || now.key === "noproxy") && (
            <>
              <button id="btn-restart" className="btn" disabled={now.key === "starting"} onClick={() => confirm("restart")}><RotateCw size={12} /><span className="hidden sm:inline">Restart</span></button>
              <button id="btn-stop" className="btn" onClick={() => confirm("stop")}><Square size={10} fill="currentColor" /><span className="hidden sm:inline">Stop</span></button>
            </>
          )}
          <button className="btn w-[32px] p-0" aria-label="Toggle theme" onClick={() => setTheme(dark ? "light" : "dark")}>{dark ? <Sun size={14} /> : <Moon size={14} />}</button>
          <span className="h-4 w-px hidden sm:inline-block" style={{ background: "var(--line)" }} />
          <AccountMenu session={session} onSignOut={async () => (await call('logout'), reloadSession())} />
        </div>
      </header>

      {(banner || error) && (
        <div className="px-5 py-2 b-b flex items-center justify-between gap-3 text-[12px] shrink-0" style={{ background: banner && !banner.bad && !error ? "var(--accent-soft)" : "var(--err-soft)" }}>
          <span style={{ color: banner && !banner.bad && !error ? "var(--accent)" : "var(--err)" }}>{error || banner?.text}</span>
          {!error && <button className="btn btn-sm" onClick={() => setBanner(null)}>Dismiss</button>}
        </div>
      )}

      <div className="app-body">
        <aside id="left-rail" className="b-r p-3 flex flex-col justify-between min-h-0" style={{ background: "var(--bg-shell)" }}>
          <div className="flex flex-col gap-3 min-h-0 overflow-auto">
            <button onClick={() => setPalette("")} className="w-full h-[32px] px-2.5 rounded-[6px] b-all flex items-center justify-between text-[12px] shrink-0 max-[980px]:hidden" style={{ background: "var(--bg-canvas)", color: "var(--ink-mut)" }}>
              <span className="inline-flex items-center gap-2"><SearchIcon size={13} />Search...</span><span className="kbd">⌘K</span>
            </button>
            <nav id="rail-groups" className="flex flex-col gap-0.5" aria-label="Navigation">
              {PAGES.map(([id, label, Icon]) => (
                <a key={id} href={to(id)} className={`nav-btn ${page === id ? "active" : ""}`} aria-current={page === id ? "page" : undefined}>
                  <span className="flex items-center gap-2.5"><Icon size={15} strokeWidth={1.6} /><span>{label}</span></span>{badge(id)}
                </a>
              ))}
            </nav>
            <div id="rail-projects" className="b-t pt-3 mt-1 flex flex-col gap-0.5">
              <div className="rail-group-label px-2.5 mb-1 text-[10.5px] font-medium uppercase tracking-[0.06em]" style={{ color: "var(--ink-mut)" }}>Projects</div>
              {projects.map((p) => {
                const list = chats.chats.filter((c) => projectOf(c) === p)
                return (
                  <button key={p} className={`nav-btn ${page === "pool" && project === p ? "active" : ""}`} onClick={() => setProject(p)}>
                    <span className="inline-flex items-center gap-2 mono text-[11.5px] min-w-0"><span className="dot" style={{ width: 6, height: 6, background: list.some((c) => c.errors) ? "var(--err)" : "var(--ok)" }} /><span className="truncate">{p}</span></span>
                    <span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{list.length}</span>
                  </button>
                )
              })}
            </div>
          </div>
          <div id="rail-footer" className="b-t pt-3 mt-3 px-1.5 flex flex-col gap-2">
            <button className="w-full flex items-center justify-between gap-2 bg-transparent border-0 p-0 cursor-pointer text-left hover:opacity-75" onClick={() => setPage("overview")} title="Open overview">
              <span className="inline-flex items-center gap-1.5 text-[11.5px] font-medium" style={{ color: "var(--ink)" }}>
                <span className="dot" style={{ width: 6, height: 6, background: now.tone }} />1× R9700
              </span>
              <span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>{gpu ? `${gpu.temp}°C · ${gpu.watts}W` : "—"}</span>
            </button>
            <button className="w-full bg-transparent border-0 p-0 cursor-pointer text-left hover:opacity-80 flex flex-col gap-1.5" onClick={() => setPage("requests")} title="Open requests">
              <span className="block h-[3px] w-full rounded-full overflow-hidden" style={{ background: "var(--bg-hover)" }}>
                <span className="block h-full" style={{ width: `${used}%`, background: "var(--ink-sec)" }} />
              </span>
              <span className="flex items-center justify-between mono text-[10px]" style={{ color: "var(--ink-mut)" }}>
                <span>Context {status?.engine ? `${Math.round(used)}%` : "—"}</span>
                <span>{status?.engine ? `${k(status.engine.kv_tokens_used)} / ${k(status.engine.kv_tokens_total)}` : "—"}</span>
              </span>
            </button>
          </div>
        </aside>

        <main id="canvas" className="min-w-0 min-h-0 overflow-auto" style={{ background: "var(--bg-canvas)" }}>
          {page === "search" && <Search chats={chats.chats} open={record} setOpen={setRecord} />}
          {page === "pool" && <Pool chats={chats.chats} error={chats.error} project={project} setProject={setProject} ui={ui} />}
          {page === "logs" && <Logs ui={ui} src={(["engine", "proxy", "events"] as const).find((s) => s === route.arg) ?? "all"} />}
          {!status && !["search", "pool", "logs"].includes(page) && <Empty title={error || "Connecting to the server…"} />}
          {status && page === "overview" && <Overview status={status} samples={samples} ui={ui} />}
          {status && page === "requests" && <Requests status={status} ui={ui} tab={route.arg === "finished" ? "finished" : "live"} />}
          {status && page === "models" && (route.arg ? <ModelDetail file={route.arg} status={status} ui={ui} /> : <Models status={status} ui={ui} />)}
          {status && page === "settings" && <Settings session={session} status={status} ui={ui} theme={theme} setTheme={setTheme} section={route.page === "settings" && route.arg ? (route.arg as Section) : "engine"} onImported={chats.reload} />}
        </main>
      </div>

      <nav id="mobile-nav" aria-label="Mobile navigation">
        {PAGES.map(([id, label, Icon]) => (
          <a key={id} href={to(id)} className={`mob-tab ${page === id ? "active" : ""}`}><Icon size={15} /><span className="truncate max-w-full">{label}</span></a>
        ))}
      </nav>

      {drawer && (
        <>
          <div id="drawer-backdrop" className="fixed inset-0 z-40" style={{ background: "rgba(15,17,21,0.22)" }} onClick={() => setDrawer(null)} />
          <aside id="drawer" className="fixed right-0 top-[56px] bottom-0 w-[380px] max-w-full b-l z-50 flex flex-col" style={{ background: "var(--bg-canvas)" }}>
            <div className="h-[48px] px-5 b-b flex items-center justify-between shrink-0"><span className="text-[12.5px] font-semibold">{drawer.title}</span><button className="btn btn-sm" onClick={() => setDrawer(null)}>Close</button></div>
            <div className="flex-1 overflow-auto p-5 text-[12px] divide-y divide-[var(--line)]">
              {Object.entries(drawer.data).map(([key, value]) => (
                <div key={key} className="flex justify-between gap-4 py-2"><span style={{ color: "var(--ink-mut)" }}>{key}</span><span className="mono break-all text-right">{String(value ?? "—")}</span></div>
              ))}
            </div>
          </aside>
        </>
      )}

      {palette !== null && (
        <div id="palette-backdrop" className="fixed inset-0 z-50 flex items-start justify-center pt-[13vh]" style={{ background: "rgba(14,15,18,0.34)" }} onClick={(e) => e.target === e.currentTarget && setPalette(null)}>
          <div className="w-[480px] max-w-[92vw] rounded-[10px] overflow-hidden b-all" style={{ background: "var(--bg-canvas)", boxShadow: "0 20px 50px rgba(0,0,0,0.22)" }}>
            <div className="p-3 b-b flex items-center gap-2.5">
              <SearchIcon size={14} style={{ color: "var(--ink-mut)" }} />
              <input id="palette-input" type="text" autoFocus value={palette} onChange={(e) => setPalette(e.target.value)} onKeyDown={(e) => e.key === "Enter" && commands[0] && runCommand(commands[0])} placeholder="Jump to page, session, or action..." className="flex-1 text-[13px]" style={{ outline: "none" }} />
              <span className="kbd">ESC</span>
            </div>
            <div className="max-h-[320px] overflow-auto divide-y divide-[var(--line)]">
              {commands.map((c, i) => (
                <button key={i} className="w-full px-3.5 py-2 flex justify-between gap-3 text-left text-[12px] row-hover border-0 bg-transparent" style={{ color: "var(--ink)" }} onClick={() => runCommand(c)}>
                  <span dir="auto" className="truncate">{c.label}</span><span className="mono text-[10.5px] shrink-0" style={{ color: "var(--ink-mut)" }}>{c.hint}</span>
                </button>
              ))}
            </div>
          </div>
        </div>
      )}

      {wizard && status && <Onboarding session={session} onAccount={reloadSession} status={status} ui={ui} onClose={async () => {
        if (!session.set_up) await call("setup-done").then(reloadSession)
        navigate("/")
      }} />}
      <Jobs jobs={jobs} engine={status?.services.engine.state} loaded={!!status?.engine} retry={(j) => submit(j.args.settings as Partial<Values>, true, !!j.args.rehearse)} />
      {toast && <div id="toast-stack" aria-live="polite"><div className="toast">{toast}</div></div>}
      <Confirm ask={ask} close={() => setAsk(null)} />
    </div>
  )
}
