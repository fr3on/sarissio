import { FitNote, rank, type Fit } from "./Models"
import { remote } from "@/lib/studio"
import { useCard } from "@/lib/card"
import { useEffect, useState, type ReactNode } from "react"
import { navigate, to, useRoute } from "@/lib/router"
import { AccountForm, Logo } from "@/components/AccountForm"
import { Seg } from "@/components/bits"
import { AgentGrid } from "@/components/AgentGrid"
import type { Session } from "@/lib/api"
import { k } from "@/lib/format"
import type { Settings, Status } from "@/lib/studio"
import { useCatalog } from "./Catalog"
import { Engines } from "./Engines"
import { DownloadLine, ModelList } from "./ModelStep"
import { SyncChats } from "./SyncChats"
import type { Ui } from "@/App"

const STEPS = [
  ["Account", "Username and password"],
  ["Engine", "What runs the model"],
  ["Model", "The checkpoint to load"],
  ["Mode", "Agents and context"],
  ["Sync", "Bring your coding agent history"],
  ["Connect", "Point your agent at Sarissio"],
] as const

/** Ready-made engine settings, by how the server will be used. Speeds are each agent's, as measured with `MEASURED_ON` on one R9700. */
const MODES = [
  { name: "Solo", help: "Fastest answers", seqs: 4, context: 524288, speed: 96 },
  { name: "Team", help: "Everyday coding", seqs: 16, context: 524288, speed: 52 },
  { name: "Swarm", help: "Many short tasks", seqs: 32, context: 524288, speed: 35 },
] as const
const MEASURED_ON = "qwen4-35b-a3b-q4.rad"
/** Words guessed ahead: 8, or 7 for Inkling-2, whose drafter does not start with 8. */
const guessFor = (model: string) => (model.startsWith("inkling") ? 7 : 8)

type Found = { error?: string; models?: { name: string; bytes: number; fit?: Fit | null }[]; engines?: { id: string; installed: boolean; inUse: boolean; canUse: boolean }[] }

/** The model folders on an NVIDIA server, each of which SGLang can be started with. */
function ServerModels() {
  const [found, setFound] = useState<Found | null>(null)
  const [chosen, setChosen] = useState("")
  const [starting, setStarting] = useState(false)
  const [said, setSaid] = useState("")
  const load = () => remote<Found>("engines", { do: "list" }).then(setFound)
  // Asked again while the engine installs, to offer the start when it is there.
  useEffect(() => {
    void load()
    const timer = setInterval(load, 5000)
    return () => clearInterval(timer)
  }, [])
  const sglang = found?.engines?.find((e) => e.id === "sglang")
  const models = [...(found?.models ?? [])].sort((x, y) => rank(x.fit) - rank(y.fit))
  const model = chosen || models[0]?.name
  const fit = models.find((m) => m.name === model)?.fit
  async function start() {
    setStarting(true)
    setSaid("")
    const r = await remote<{ error?: string; restored?: boolean }>("engines", { do: "use", engine: "sglang", model })
    setSaid(r.error ?? (r.restored ? "The model did not start. The server's logs say why." : ""))
    await load()
    setStarting(false)
  }
  if (!found) return <div className="text-[13px]" style={{ color: "var(--ink-mut)" }}>Reading…</div>
  return (
    <div className="flex flex-col gap-2">
      {models.map((m) => (
        <label key={m.name} className="flex items-center gap-3 rounded-[10px] b-all px-4 py-3 cursor-pointer" style={{ background: "var(--bg-canvas)" }}>
          <input type="radio" name="server-model" checked={model === m.name} onChange={() => setChosen(m.name)} />
          <span className="min-w-0 flex-1 text-[14px] font-semibold truncate">{m.name}<span className="font-normal"><FitNote fit={m.fit} /></span></span>
          <span className="mono text-[11.5px]" style={{ color: "var(--ink-mut)" }}>{(m.bytes / 1e9).toFixed(1)} GB</span>
        </label>
      ))}
      {!models.length && <div className="rounded-[10px] px-4 py-6 text-center text-[12.5px]" style={{ border: "1px dashed var(--line)", color: "var(--ink-mut)" }}>No models on this server yet. Put a model folder in <span className="mono">~/.local/share/sarissio/models</span>.</div>}
      {!!models.length && (
        sglang?.inUse ? <div className="text-[12.5px]" style={{ color: "var(--ok)" }}>SGLang has the model. The server is ready when it finishes loading; you can continue.</div>
          : <button className="btn btn-primary self-start mt-2" disabled={!sglang?.canUse || starting || fit?.level === "no"} onClick={start}>{starting ? "Loading, a few minutes…" : sglang?.installed ? "Load this model" : "Waiting for SGLang to install…"}</button>
      )}
      {said && <div role="status" className="text-[12px]" style={{ color: "var(--warn)" }}>{said}</div>}
    </div>
  )
}

type Props = { session: Session; onAccount: () => void; status?: Status; ui?: Ui; onClose?: () => void }

/** The full-page setup. Without an account only the first step can be used. */
export function Onboarding({ session, onAccount, status, ui, onClose }: Props) {
  const gpuCard = useCard()
  // Each step has its own address: /setup/model and so on.
  const route = useRoute()
  const first = !session.set_up
  // "full" chooses a model and mode, "engine" installs one first, "none" has nothing to choose:
  // the engine is run outside Sarissio, or SGLang already serves. Decided once, so that the
  // steps stay while the engine is being installed and started.
  const [flow, setFlow] = useState<"full" | "engine" | "none" | null>(null)
  useEffect(() => {
    if (!status || flow) return
    if (!status.external && !status.sglang) return setFlow("full")
    // Another engine run by hand, or one not on an NVIDIA card: there is nothing to do here.
    if (!status.nvidia_only || (status.external && status.services.engine.state === "active")) return setFlow("none")
    void remote<{ engines: { id: string; installed: boolean; canInstall: boolean }[]; error?: string }>("engines", { do: "list" }).then((r) => {
      const sglang = r.engines?.find((e) => e.id === "sglang")
      setFlow(sglang && (sglang.canInstall || sglang.installed) ? "engine" : "none")
    })
  }, [status, flow])
  const steps = STEPS.filter(([name]) => (flow === "engine" ? name !== "Mode" : name !== "Engine"))
  const named = steps.findIndex(([name]) => name.toLowerCase() === (route.page === "setup" ? route.arg : ""))
  const step = !session.signed_in ? 0 : named >= 0 ? named : 1
  const at = steps[step][0]
  const setStep = (i: number) => navigate(to("setup", steps[i][0].toLowerCase()))
  const nothingToChoose = flow === "none" && session.signed_in && first
  useEffect(() => {
    if (nothingToChoose) onClose?.()
  }, [nothingToChoose])
  useEffect(() => {
    if (session.signed_in && !flow) return
    if (location.pathname !== `/setup/${at.toLowerCase()}`) history.replaceState(null, "", `/setup/${at.toLowerCase()}`)
  }, [at, flow])
  const [draft, setDraft] = useState<Partial<Settings>>({})
  const value = status ? { ...status.settings, ...draft } : null
  const changes = status ? Object.fromEntries(Object.entries(draft).filter(([key, v]) => v !== status.settings[key as keyof Settings])) : {}
  const locked = !session.signed_in
  const [custom, setCustom] = useState(false)
  const catalog = useCatalog()
  const ahead = guessFor(value?.model ?? "")
  // The card with this many agents; "edited" when something else about it was changed.
  const chosen = value && MODES.find((m) => m.seqs === value.seqs)
  const edited = !!chosen && (chosen.context !== value.context || ahead !== value.guess)
  const pick = (m: (typeof MODES)[number]) => setDraft({ ...draft, seqs: m.seqs, context: m.context, guess: ahead })
  // A new server starts on the recommended mode; one already set up keeps what it has until a card is picked.
  const fresh = first && draft.seqs === undefined && !custom

  function next() {
    // Leaving the mode step applies the model and mode together, after asking: one restart.
    const picked = at === "Mode" && fresh && status ? { ...changes, ...Object.fromEntries(Object.entries({ seqs: MODES[1].seqs, context: MODES[1].context, guess: ahead }).filter(([key, v]) => v !== status.settings[key as keyof Settings])) } : changes
    if (at === "Mode" && Object.keys(picked).length) return ui?.apply(picked, "Apply these settings?", () => (setDraft({}), setStep(step + 1)))
    if (step === steps.length - 1) return onClose?.()
    setStep(step + 1)
  }

  const head = (title: string, help: ReactNode) => (
    <div className="mb-7">
      <div className="mono text-[11px] uppercase tracking-[0.08em]" style={{ color: "var(--ink-mut)" }}>Step 0{step + 1} · {at}</div>
      <h2 className="text-[24px] font-semibold tracking-[-0.03em] mt-1.5 mb-0">{title}</h2>
      <p className="text-[13.5px] mt-1.5 mb-0 leading-relaxed" style={{ color: "var(--ink-sec)" }}>{help}</p>
    </div>
  )

  if (session.signed_in && !flow) return null

  return (
    <div className="fixed inset-0 z-40 overflow-auto grid grid-cols-1 content-start lg:content-stretch lg:grid-cols-[340px_minmax(0,1fr)] lg:auto-rows-[minmax(100%,max-content)]" style={{ background: "var(--bg-shell)" }}>
      <aside className="lg:sticky lg:top-0 lg:self-start lg:h-screen lg:overflow-auto lg:border-r border-b lg:border-b-0 p-7 lg:p-10 flex flex-col justify-between gap-8" style={{ background: "var(--bg-canvas)", borderColor: "var(--line)" }}>
        <div className="flex flex-col gap-8">
          <Logo />
          <div className="hidden lg:block">
            <h1 className="text-[20px] font-semibold tracking-[-0.025em] leading-snug m-0">Local inference server for your coding agents.</h1>
            <p className="text-[12.5px] mt-2 mb-0 leading-relaxed" style={{ color: "var(--ink-mut)" }}>Set up your account, model and chat sync in a few short steps.</p>
          </div>
          <nav className="flex lg:flex-col gap-2 lg:gap-1 overflow-x-auto" aria-label="Setup steps">
            {steps.map(([name, help], i) => (
              <button key={name} disabled={(locked && i > 0) || (first && i > step)} aria-current={i === step ? "step" : undefined} onClick={() => setStep(i)}
                className="flex items-start gap-3 px-2.5 py-2.5 rounded-[8px] border-0 cursor-pointer text-left shrink-0 lg:w-full disabled:cursor-default"
                style={{ background: i === step ? "var(--bg-hover)" : "transparent", color: "var(--ink)" }}>
                <span className="w-[22px] h-[22px] rounded-full flex items-center justify-center shrink-0 mono text-[10.5px] font-semibold mt-0.5"
                  style={i === step ? { background: "var(--ink)", color: "var(--bg-canvas)" } : i < step ? { background: "var(--ok-soft)", color: "var(--ok)" } : { background: "var(--bg-shell)", color: "var(--ink-mut)" }}>
                  {i < step ? "✓" : `0${i + 1}`}
                </span>
                <span className="min-w-0">
                  <span className="text-[13px] block font-medium" style={{ color: i === step ? "var(--ink)" : "var(--ink-mut)" }}>{name}</span>
                  <span className="text-[11.5px] hidden lg:block" style={{ color: "var(--ink-mut)" }}>{help}</span>
                </span>
              </button>
            ))}
          </nav>
        </div>
        {value && status && (
          <div className="hidden lg:flex flex-col gap-1.5 b-t pt-5 mono text-[11px]" style={{ color: "var(--ink-mut)" }}>
            {([["Card", status.gpu ? `${gpuCard.short} · ${(status.gpu.total / 2 ** 30).toFixed(1)} GB` : gpuCard.short], ["Model", value.model || "—"], ["Limits", value.seqs ? `${k(value.context)} · ${value.seqs} slots` : "—"]] as const).map(([name, v]) => (
              <div key={name} className="flex justify-between gap-2"><span>{name}</span><span className="truncate" style={{ color: "var(--ink)" }}>{v}</span></div>
            ))}
          </div>
        )}
      </aside>

      <div className="flex flex-col min-h-0">
        {at !== "Account" && at !== "Model" && at !== "Engine" && status && ui && <DownloadLine status={status} apply={(changes, title) => ui.apply(changes, title)} />}
        {onClose && !first && (
          <div className="flex justify-end px-6 lg:px-10 pt-6">
            <button className="btn btn-sm" onClick={onClose}>Close setup</button>
          </div>
        )}
        <main className="flex-1 flex flex-col justify-center px-6 sm:px-10 lg:px-16 py-10 max-w-[720px] w-full mx-auto">
          {at === "Account" && (
            session.account ? head("Your account is ready", <>Signed in as <b>{session.account}</b>.</>) : (
              <>
                {head("Create your account", "Nothing here can be used without it.")}
                <AccountForm session={session} onDone={onAccount} />
              </>
            )
          )}
          {at === "Engine" && status && (
            <>
              {head("Install the engine", "SGLang runs models on your NVIDIA card. Install it here, then load a model in the next step. You can continue while it installs.")}
              <Engines started={() => {}} />
            </>
          )}
          {at === "Model" && flow === "engine" && (
            <>
              {head("Choose your model", "The models on this server. SGLang serves the one you load.")}
              <ServerModels />
            </>
          )}
          {at === "Model" && flow !== "engine" && status && value && (
            <>
              {head("Choose your model", "It is loaded when the server starts.")}
              <ModelList status={status} chosen={value.model} choose={(model) => setDraft({ ...draft, model })} catalog={catalog} />
            </>
          )}
          {at === "Mode" && status && value && (() => {
            const shown = fresh ? { ...value, seqs: MODES[1].seqs, context: MODES[1].context, guess: ahead } : value
            const pool = status.engine?.kv_tokens_total ?? 0
            const muted = { color: "var(--ink-mut)" }
            return (
              <>
                {head("How many agents at once?", "They share the card's speed and memory. You can change this later in Settings.")}
                <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                  {MODES.map((m) => {
                    const on = fresh ? m.name === "Team" : chosen?.name === m.name
                    return (
                      <button key={m.name} aria-pressed={on} onClick={() => pick(m)} className="rounded-[10px] b-all p-3 text-left cursor-pointer" style={{ background: "var(--bg-canvas)", color: "var(--ink)", ...(on ? { borderColor: "var(--ink)", boxShadow: "0 0 0 1px var(--ink)" } : {}) }}>
                        <span className="flex items-center justify-between gap-2 text-[13.5px] font-semibold">
                          {m.name}
                          {on && !fresh && edited ? <span className="mono text-[10px] font-medium rounded-full px-1.5 py-0.5 b-all" style={{ color: "var(--accent)" }}>edited</span>
                            : m.name === "Team" && <span className="mono text-[10px] font-medium rounded-full px-1.5 py-0.5" style={{ background: "var(--ok-soft)", color: "var(--ok)" }}>usual</span>}
                        </span>
                        <span className="block text-[11.5px]" style={muted}>{m.help}</span>
                        <span className="block mono text-[28px] font-semibold mt-3 leading-tight">{m.seqs}</span>
                        <span className="block text-[11.5px]" style={muted}>agents at once</span>
                        <span className="grid gap-[2px] mt-2.5" style={{ gridTemplateColumns: "repeat(16, 1fr)" }} aria-hidden="true">
                          {Array.from({ length: 32 }, (_, i) => <i key={i} className="h-[5px] rounded-[1px]" style={{ background: i < m.seqs ? "var(--ink)" : "var(--line)" }} />)}
                        </span>
                        {(pool > 0 || value.model === MEASURED_ON) && (
                          <span className="block b-t mt-3 pt-2 text-[11.5px]">
                            {pool > 0 && <span className="flex justify-between gap-2"><span style={muted}>Memory each</span><span className="mono">{k(pool / m.seqs)}</span></span>}
                            {value.model === MEASURED_ON && <span className="flex justify-between gap-2"><span style={muted}>Speed each</span><span className="mono">~{m.speed} tok/s</span></span>}
                          </span>
                        )}
                      </button>
                    )
                  })}
                </div>
                <div className="mt-2 text-[12px]" style={muted}>{pool > 0 && "“Memory each” is when every agent is busy. "}One chat can grow to {shown.context / 1024}k.</div>
                <div className="rounded-[10px] b-all mt-3.5" style={{ background: "var(--bg-canvas)" }}>
                  <button className="w-full flex items-center justify-between gap-3 flex-wrap px-3.5 py-3 border-0 bg-transparent cursor-pointer text-left text-[13px]" style={{ color: "var(--ink)" }} aria-expanded={custom} onClick={() => setCustom(!custom)}>
                    <b>{custom ? "▾" : "▸"} Fine-tune</b>
                    <span className="mono text-[12px]" style={muted}>{shown.seqs} agents · {shown.context / 1024}k · guess-ahead {shown.guess > 0 ? shown.guess : "off"}</span>
                  </button>
                  {custom && (
                    <>
                      <div className="flex items-center justify-between gap-4 flex-wrap px-3.5 py-2.5 b-t text-[13px]">
                        Agents at once
                        <Seg value={value.seqs} onChange={(seqs) => setDraft({ ...draft, seqs })} options={[[4, "4"], [8, "8"], [12, "12"], [16, "16"], [24, "24"], [32, "32"]]} />
                      </div>
                      <div className="flex items-center justify-between gap-4 flex-wrap px-3.5 py-2.5 b-t text-[13px]">
                        <span>Largest chat<span className="block text-[11.5px]" style={muted}>How far one conversation can grow</span></span>
                        <Seg value={value.context} onChange={(context) => setDraft({ ...draft, context })} options={[[65536, "64k"], [131072, "128k"], [262144, "256k"], [524288, "512k"]]} />
                      </div>
                      <div className="flex items-center justify-between gap-4 flex-wrap px-3.5 py-2.5 b-t text-[13px]">
                        <span>Guess-ahead<span className="block text-[11.5px]" style={muted}>Writes several words per step</span></span>
                        <Seg value={value.guess} onChange={(guess) => setDraft({ ...draft, guess })} options={[[0, "off"], ...(ahead === 7 ? [[3, "3"], [7, "7"]] : [[4, "4"], [8, "8"]]) as [number, string][]]} />
                      </div>
                    </>
                  )}
                </div>
                <div className="flex items-center justify-between gap-4 rounded-[10px] b-all mt-3.5 px-3.5 py-3 text-[13px]" style={{ background: "var(--bg-canvas)" }}>
                  <span>
                    <b>Require an API key</b>
                    <span className="block text-[11.5px]" style={muted}>{value.auth ? "Each agent needs the key. You get it in the last step." : "Off: anyone on your network can use the model."}</span>
                  </span>
                  <label className="switch">
                    <input type="checkbox" aria-label="Require an API key" checked={value.auth} onChange={(e) => setDraft({ ...draft, auth: e.target.checked })} />
                    <span className="switch-track"><span className="switch-knob" /></span>
                  </label>
                </div>
              </>
            )
          })()}
          {at === "Sync" && (
            <>
              {head("Bring your chats", "Run the sync program on the computer with your chats, then switch on the projects to keep on the server. Keys are removed by pattern (it can miss some).")}
              <SyncChats />
            </>
          )}
          {at === "Connect" && status && ui && (
            <>
              {head("Connect your coding agent", <>Use this address and the model name <span className="mono">sarissio</span>.</>)}
              {status.settings.auth && (
                <div className="flex items-center justify-between gap-3 flex-wrap mb-4 p-3 rounded-[10px] b-all text-[12.5px]">
                  <span>Your agents need the API key.</span>
                  <button className="btn btn-sm" onClick={() => void remote<{ key: string }>("key").then((r) => (r.error ? ui.toast(r.error) : ui.copy(r.key, "API key copied")))}>Copy API key</button>
                </div>
              )}
              <AgentGrid status={status} copy={ui.copy} />
            </>
          )}

          {!locked && (
            <div className="mt-10 pt-5 b-t flex items-center justify-between gap-3">
              <button className="btn" style={step === 0 || (first && step === 1) ? { visibility: "hidden" } : undefined} onClick={() => setStep(step - 1)}>Back</button>
              <div className="flex items-center gap-3">
                <span className="mono text-[11px] hidden sm:inline" style={{ color: "var(--ink-mut)" }}>{step + 1} / {steps.length}</span>
                <button className="btn btn-primary" onClick={next}>{step === steps.length - 1 ? "Launch Sarissio" : "Continue →"}</button>
              </div>
            </div>
          )}
        </main>
      </div>
    </div>
  )
}
