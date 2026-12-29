import { BootStrip } from "@/components/Boot"
import { scheme } from "@/lib/scheme"
import { useEffect, useState, type ReactNode } from "react"
import { Empty } from "@/components/bits"
import { Confirm, type Ask } from "@/components/Confirm"
import { Jobs } from "@/components/Jobs"
import { useChats, chatOf, nameOf, projectOf } from "@/lib/chats"
import { navigate, to, useRoute } from "@/lib/router"
import { noEngine, useStatus, type Settings as Values, type Status } from "@/lib/studio"
import { call, copyText, type Session } from "@/lib/api"
import { Drawer, type Inspected } from "@/shell/Drawer"
import { Header } from "@/shell/Header"
import { MobileNav } from "@/shell/MobileNav"
import { MENU, PAGES, type Page } from "@/shell/pages"
import { Palette, type Command } from "@/shell/Palette"
import { Rail } from "@/shell/Rail"
import { stateOf } from "@/shell/state"
import { useControl } from "@/shell/useControl"
import { useJobs, type Banner } from "@/shell/useJobs"
import { useTheme, type Theme } from "@/shell/useTheme"
import { GraphMap } from "@/views/GraphMap"
import { Logs } from "@/views/Logs"
import { Models } from "@/views/Models"
import { ModelDetail } from "@/views/ModelDetail"
import { Profile } from "@/views/Profile"
import { Overview } from "@/views/Overview"
import { Pool } from "@/views/Pool"
import { Project } from "@/views/Project"
import { ProjectChat } from "@/views/ProjectChat"
import { Projects } from "@/views/Projects"
import { Requests } from "@/views/Requests"
import { Search } from "@/views/Search"
import { Settings, type Section } from "@/views/Settings"
import { Onboarding } from "@/views/Onboarding"
import { DownloadLine } from "@/views/ModelStep"

/** Move to the other scheme once this one stops being answered; stay if the change did not happen. */
function follow(secure: boolean, tries = 30) {
  if (location.protocol === (secure ? "https:" : "http:")) return
  const move = () => location.replace(`${secure ? "https" : "http"}://${location.host}${location.pathname}`)
  setTimeout(() => fetch("/", { cache: "no-store" }).then((r) => (r.status === 403 ? move() : tries > 0 && follow(secure, tries - 1)), move), 1000)
}

export type { Theme }

/** What any page may ask of the app. */
export type Ui = {
  go: (page: Page) => void
  settings: (section: Section) => void
  restart: () => void
  confirm: (ask: Ask) => void
  openChat: (id: string) => void
  inspect: (title: string, data: object) => void
  copy: (text: string, note?: string) => void
  toast: (note: string) => void
  apply: (changes: Partial<Values>, title: string, done?: () => void, rehearse?: boolean) => void
  tone: string
  blocked: ReactNode | null
}

export default function App({ name, session, reloadSession }: { name: string; session: Session; reloadSession: () => void }) {
  const route = useRoute()
  // "/setup" is the wizard, over the settings page.
  // Until the first setup is finished, it is the only thing shown.
  // The wizard sets up Radiance, so a server with its own engine only makes the account there.
  const [external, setExternal] = useState(false)
  const wizard = (route.page === "setup" && !external) || !session.set_up
  const opened = !wizard && route.page === "project" ? route.arg : ""
  const page: Page = wizard ? "settings" : opened ? "projects" : (PAGES.find(([id]) => id === route.page)?.[0] ?? "overview")
  const setPage = (next: Page) => navigate(to(next))
  const { theme, setTheme, dark } = useTheme()
  const [ask, setAsk] = useState<Ask | null>(null)
  const [toast, setToast] = useState("")
  const [banner, setBanner] = useState<Banner>(null)
  const [drawer, setDrawer] = useState<Inspected | null>(null)
  const [palette, setPalette] = useState<string | null>(null)
  const record = page === "search" ? route.arg : ""
  const project = (page === "pool" && route.arg) || "all"
  const setRecord = (id: string) => navigate(to("search", id))
  const setProject = (name: string) => navigate(to("pool", name === "all" ? "" : name))
  const { status, error, samples, reload } = useStatus()
  // An NVIDIA server keeps the setup open: installing and loading are its steps there.
  const elsewhere = (!!status?.external || !!status?.sglang) && !status?.nvidia_only
  if (status && elsewhere !== external) setExternal(elsewhere)
  const chats = useChats(["overview", "pool", "map", "search", "project", "projects"].includes(route.page))
  const now = stateOf(status, error)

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
      } else if (!e.metaKey && !e.ctrlKey && /^[1-8]$/.test(e.key) && !(e.target as HTMLElement).closest("input,select,textarea")) navigate(to(MENU[Number(e.key) - 1][0]))
    }
    addEventListener("keydown", keys)
    return () => removeEventListener("keydown", keys)
  }, [])

  const { control, confirm } = useControl(status, reload, setAsk, setBanner)
  const { jobs, submit } = useJobs(reload, setBanner)

  // An engine run outside Sarissio cannot be started or stopped from here.
  const canStart = !status?.external && (now.key === "stopped" || now.key === "failed" || now.key === "nogateway")
  const ui: Ui = {
    go: setPage,
    restart: () => confirm("restart"),
    confirm: setAsk,
    settings: (s) => navigate(to("settings", s === "engine" ? "" : s)),
    openChat: (id) => {
      const chat = chatOf(chats.chats, id)
      if (chat) navigate(to("project", projectOf(chat), id))
      else setRecord(id)
    },
    inspect: (title, data) => setDrawer({ title, data }),
    copy: (text, note = "Copied") => copyText(text).then(() => setToast(note), () => setToast("Could not copy")),
    toast: setToast,
    apply: (changes, title, done, rehearse = false) => {
      const gateway = ["threshold", "listen", "timeout", "auth", "https"]
      // The servers pick a certificate up by themselves.
      const https = "https" in changes
      const none = https && Object.keys(changes).length === 1
      const restarts = rehearse || Object.keys(changes).some((key) => !gateway.includes(key))
      // The same rule as the server's: two models on one card must both fit on it.
      const size = (file: string) => status?.models.find((m) => m.file === file)?.bytes ?? 0
      const second = status?.settings.second ?? ""
      const dropped = !!changes.model && !!second && (status?.cards ?? 1) < 2 && !!status?.gpu && size(changes.model) + size(second) > status.gpu.total
      const text = [
        dropped ? `${second.replace(/\.rad$/, "")} does not fit on the card beside it, so it is taken out of the mix.` : "",
        rehearse ? "A rehearsal: the engine restarts, the change is treated as failed, and it restarts again with the old settings. Agents wait a few minutes." : none ? "Nothing restarts." : restarts ? "The engine restarts: agents wait a minute or two. If it cannot answer afterwards, the old settings are put back." : "Only the gateway restarts, for a moment.",
        "listen" in changes || "auth" in changes ? "Your agents stop working until their address or key is updated to match." : "",
        !https ? "" : changes.https ? "This page moves to https://. Your browser warns until this computer trusts the certificate. Agents and chat sync need the new address." : "This page moves back to http://. Agents and chat sync need the new address.",
      ].join(" ")
      setAsk({ title, text, yes: "Apply", run: () => {
        submit(changes, false, rehearse, done)
        if (https) follow(!!changes.https)
      } })
    },
    tone: now.tone,
    blocked:
      status && noEngine(status) ? <Empty title="No engine yet">Install SGLang to run a model on this card.<div><a className="btn btn-primary mt-4 inline-block" href="/setup/engine">Install the engine</a></div></Empty>
      : now.key === "stopped" ? <Empty title="Server is stopped">Start the engine to load the model into GPU memory.<div><button className="btn btn-primary mt-4" onClick={() => control("start")}>Start Server</button></div></Empty>
      : now.key === "failed" ? <Empty title="Engine failed to start" tone="var(--err)"><span className="block max-w-[640px] mx-auto break-words">{status?.crash?.includes("fp8 dtypes") ? "This card cannot run this model's FP8 format. Load another model." : status?.crash ?? "The logs say why."}</span><span className="flex justify-center gap-2 mt-4">{status?.sglang && /memory/i.test(status.crash ?? "") && <a className="btn btn-primary" href="/settings/memory">Change memory settings</a>}{status?.sglang && <a className="btn" href="/models">Choose a model</a>}<button className="btn" onClick={() => setPage("logs")}>Open Logs</button></span></Empty>
      : now.key === "starting" ? <Empty title={`${now.text} the engine…`} tone="var(--warn)">{status?.boot ? "Its progress is at the top of the page." : "A large model takes a few minutes."}</Empty>
      : null,
  }

  const commands: Command[] = [
    ...PAGES.map(([id, label]) => ({ label, hint: "page", run: () => setPage(id) })),
    ...(canStart ? [{ label: "Start server", hint: "action", run: () => control("start") }] : status?.external ? [] : [{ label: "Restart engine", hint: "action", run: () => confirm("restart") }, { label: "Stop engine", hint: "action", run: () => confirm("stop") }]),
    { label: "Copy server URL", hint: "action", run: () => status && ui.copy(`${scheme(status)}://${status.address}/v1`) },
    ...chats.chats.map((c) => ({ label: nameOf(c), hint: projectOf(c), run: () => ui.openChat(c.id) })),
  ]
  return (
    <div className="flex flex-col h-screen overflow-hidden">
      <Header name={name} page={page} arg={route.arg} now={now} canStart={canStart} external={!!status?.external} dark={dark} toggleTheme={() => setTheme(dark ? "light" : "dark")}
        home={() => setPage("overview")} start={() => control("start")} confirm={confirm} session={session} reloadSession={reloadSession} />

      {(banner || error) && (
        <div className="px-5 py-2 b-b flex items-center justify-between gap-3 text-[12px] shrink-0" style={{ background: banner && !banner.bad && !error ? "var(--accent-soft)" : "var(--err-soft)" }}>
          <span style={{ color: banner && !banner.bad && !error ? "var(--accent)" : "var(--err)" }}>{error || banner?.text}</span>
          {!error && <button className="btn btn-sm" onClick={() => setBanner(null)}>Dismiss</button>}
        </div>
      )}

      <div className="app-body">
        <Rail page={page} project={opened || project} chats={chats.chats} status={status} now={now} search={() => setPalette("")} go={setPage} setProject={(name) => navigate(to("project", name))} />

        <main id="canvas" className="min-w-0 min-h-0 overflow-auto" style={{ background: "var(--bg-canvas)" }}>
          {status?.boot && now.key === "starting" && !wizard && <BootStrip boot={status.boot} />}
          {status && !wizard && page !== "models" && <DownloadLine status={status} apply={(changes, title) => ui.apply(changes, title)} />}
          {page === "search" && <Search chats={chats.chats} open={record} setOpen={setRecord} />}
          {page === "projects" && !opened && <Projects chats={chats.chats} />}
          {opened && route.sub && <ProjectChat key={opened} name={opened} chats={chats.chats} at={route.sub} />}
          {opened && !route.sub && <Project key={opened} name={opened} chats={chats.chats} ui={ui} />}
          {page === "pool" && !opened && <Pool chats={chats.chats} error={chats.error} project={project} setProject={setProject} ui={ui} />}
          {page === "map" && <GraphMap chats={chats.chats} error={chats.error} ui={ui} />}
          {page === "logs" && <Logs ui={ui} view={(["raw", "engine", "gateway", "events"] as const).find((s) => s === route.arg) ?? "requests"} />}
          {!status && !["search", "pool", "map", "logs", "projects"].includes(page) && <Empty title={error || "Connecting to the server…"} />}
          {status && page === "profile" && <Profile usage={route.arg === "usage"} status={status} ui={ui} session={session} dark={dark} setDark={(on) => setTheme(on ? "dark" : "light")} signOut={async () => (await call("logout"), reloadSession())} />}
          {status && page === "overview" && <Overview status={status} samples={samples} ui={ui} chats={chats.chats} />}
          {status && page === "requests" && <Requests status={status} ui={ui} tab={route.arg === "finished" ? "finished" : "live"} />}
          {status && page === "models" && (route.arg ? <ModelDetail file={route.arg} status={status} ui={ui} /> : <Models status={status} ui={ui} />)}
          {status && page === "settings" && <Settings samples={samples} session={session} status={status} ui={ui} theme={theme} setTheme={setTheme} section={route.page === "settings" && route.arg && !["engines", "versions"].includes(route.arg) ? (route.arg as Section) : "engine"} onImported={chats.reload} />}
        </main>
      </div>

      <MobileNav page={page} now={now} canStart={canStart} external={!!status?.external} start={() => control("start")} confirm={confirm} />

      {drawer && <Drawer drawer={drawer} close={() => setDrawer(null)} />}
      {palette !== null && <Palette text={palette} setText={setPalette} all={commands} />}

      {wizard && status && <Onboarding session={session} onAccount={reloadSession} status={status} ui={ui} onClose={async () => {
        if (!session.set_up) await call("setup-done").then(reloadSession)
        navigate("/")
      }} />}
      <Jobs jobs={jobs} status={status} retry={(j) => submit(j.args.settings as Partial<Values>, true, !!j.args.rehearse)} />
      {toast && <div id="toast-stack" aria-live="polite"><div className="toast">{toast}</div></div>}
      <Confirm ask={ask} close={() => setAsk(null)} />
    </div>
  )
}
