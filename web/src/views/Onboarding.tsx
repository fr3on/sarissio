import { useEffect, useState, type ReactNode } from "react"
import { navigate, to, useRoute } from "@/lib/router"
import { AccountForm, Logo } from "@/components/AccountForm"
import { Seg } from "@/components/bits"
import { AgentGrid } from "@/components/AgentGrid"
import type { Session } from "@/lib/api"
import { k } from "@/lib/format"
import type { Settings, Status } from "@/lib/studio"
import { gigabytes, vision } from "./Models"
import { SyncChats } from "./SyncChats"
import type { Ui } from "@/App"

const STEPS = [
  ["Account", "Username and password"],
  ["Model", "Checkpoint, context & slots"],
  ["Sync", "Bring your coding agent history"],
  ["Connect", "Point your agent at Sarissio"],
] as const

type Props = { session: Session; onAccount: () => void; status?: Status; ui?: Ui; onClose?: () => void }

/** The full-page setup. Without an account only the first step can be used. */
export function Onboarding({ session, onAccount, status, ui, onClose }: Props) {
  // Each step has its own address: /setup/model and so on.
  const route = useRoute()
  const named = STEPS.findIndex(([name]) => name.toLowerCase() === (route.page === "setup" ? route.arg : ""))
  const step = !session.signed_in ? 0 : named >= 0 ? named : 1
  const setStep = (i: number) => navigate(to("setup", STEPS[i][0].toLowerCase()))
  const first = !session.set_up
  useEffect(() => {
    if (location.pathname !== `/setup/${STEPS[step][0].toLowerCase()}`) {
      history.replaceState(null, "", `/setup/${STEPS[step][0].toLowerCase()}`)
    }
  }, [step])
  const [draft, setDraft] = useState<Partial<Settings>>({})
  const value = status ? { ...status.settings, ...draft } : null
  const changes = status ? Object.fromEntries(Object.entries(draft).filter(([key, v]) => v !== status.settings[key as keyof Settings])) : {}
  const locked = !session.signed_in

  function next() {
    // Leaving the model step applies what was changed, after asking.
    if (step === 1 && Object.keys(changes).length) return ui?.apply(changes, "Apply these settings?", () => (setDraft({}), setStep(2)))
    if (step === STEPS.length - 1) return onClose?.()
    setStep(step + 1)
  }

  const head = (title: string, help: ReactNode) => (
    <div className="mb-7">
      <div className="mono text-[11px] uppercase tracking-[0.08em]" style={{ color: "var(--ink-mut)" }}>Step 0{step + 1} · {STEPS[step][0]}</div>
      <h2 className="text-[24px] font-semibold tracking-[-0.03em] mt-1.5 mb-0">{title}</h2>
      <p className="text-[13.5px] mt-1.5 mb-0 leading-relaxed" style={{ color: "var(--ink-sec)" }}>{help}</p>
    </div>
  )

  return (
    <div className="fixed inset-0 z-40 overflow-auto grid grid-cols-1 content-start lg:content-stretch lg:grid-cols-[340px_minmax(0,1fr)] lg:auto-rows-[minmax(100%,max-content)]" style={{ background: "var(--bg-shell)" }}>
      <aside className="lg:sticky lg:top-0 lg:self-start lg:h-screen lg:overflow-auto lg:border-r border-b lg:border-b-0 p-7 lg:p-10 flex flex-col justify-between gap-8" style={{ background: "var(--bg-canvas)", borderColor: "var(--line)" }}>
        <div className="flex flex-col gap-8">
          <Logo />
          <div className="hidden lg:block">
            <h1 className="text-[20px] font-semibold tracking-[-0.025em] leading-snug m-0">Local inference server for your coding agents.</h1>
            <p className="text-[12.5px] mt-2 mb-0 leading-relaxed" style={{ color: "var(--ink-mut)" }}>Set up your account, model and chat sync in four short steps.</p>
          </div>
          <nav className="flex lg:flex-col gap-2 lg:gap-1 overflow-x-auto" aria-label="Setup steps">
            {STEPS.map(([name, help], i) => (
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
            {([["Card", status.gpu ? `R9700 · ${(status.gpu.total / 2 ** 30).toFixed(1)} GB` : "R9700"], ["Model", value.model], ["Limits", `${k(value.context)} · ${value.seqs} slots`]] as const).map(([name, v]) => (
              <div key={name} className="flex justify-between gap-2"><span>{name}</span><span className="truncate" style={{ color: "var(--ink)" }}>{v}</span></div>
            ))}
          </div>
        )}
      </aside>

      <div className="flex flex-col min-h-0">
        {onClose && !first && (
          <div className="flex justify-end px-6 lg:px-10 pt-6">
            <button className="btn btn-sm" onClick={onClose}>Close setup</button>
          </div>
        )}
        <main className="flex-1 flex flex-col justify-center px-6 sm:px-10 lg:px-16 py-10 max-w-[720px] w-full mx-auto">
          {step === 0 && (
            session.account ? head("Your account is ready", <>Signed in as <b>{session.account}</b>.</>) : (
              <>
                {head("Create your account", "Nothing here can be used without it.")}
                <AccountForm session={session} onDone={onAccount} />
              </>
            )
          )}
          {step === 1 && status && value && (
            <>
              {head("Choose your model", "It is loaded into GPU memory when the server starts.")}
              <div className="divide-y b-t b-b">
                {status.models.filter((m) => m.task !== "decision").map((m) => (
                  <label key={m.file} className="py-3.5 flex items-center justify-between gap-4 cursor-pointer">
                    <span className="flex items-center gap-3">
                      <input type="radio" name="onboard-model" checked={value.model === m.file} onChange={() => setDraft({ ...draft, model: m.file })} />
                      <span><span className="mono text-[12.5px] block">{m.file}</span><span className="text-[11.5px]" style={{ color: "var(--ink-mut)" }}>{vision(m) ? "Reads images" : "Text only"}</span></span>
                    </span>
                    <span className="mono text-[11.5px]">{gigabytes(m.bytes)}</span>
                  </label>
                ))}
              </div>
              <div className="flex items-center justify-between gap-4 flex-wrap mt-5 text-[13px]">
                Context size
                <Seg value={value.context} onChange={(context) => setDraft({ ...draft, context })} options={[[65536, "64k"], [131072, "128k"], [262144, "256k"], [524288, "512k"]]} />
              </div>
              <div className="flex items-center justify-between gap-4 flex-wrap mt-3 text-[13px]">
                Agents at once
                <Seg value={value.seqs} onChange={(seqs) => setDraft({ ...draft, seqs })} options={[[4, "4"], [8, "8"], [12, "12"]]} />
              </div>
            </>
          )}
          {step === 2 && (
            <>
              {head("Bring your chats", "Run the sync program on the computer with your chats, then switch on the projects to keep on the server. Keys are removed by pattern (it can miss some).")}
              <SyncChats />
            </>
          )}
          {step === 3 && status && ui && (
            <>
              {head("Connect your coding agent", <>Use this address and the model name <span className="mono">qwen4</span>.</>)}
              <AgentGrid status={status} copy={ui.copy} />
            </>
          )}

          {!locked && (
            <div className="mt-10 pt-5 b-t flex items-center justify-between gap-3">
              <button className="btn" style={step === 0 || (first && step === 1) ? { visibility: "hidden" } : undefined} onClick={() => setStep(step - 1)}>Back</button>
              <div className="flex items-center gap-3">
                <span className="mono text-[11px] hidden sm:inline" style={{ color: "var(--ink-mut)" }}>{step + 1} / {STEPS.length}</span>
                <button className="btn btn-primary" onClick={next}>{step === STEPS.length - 1 ? "Launch Sarissio" : "Continue →"}</button>
              </div>
            </div>
          )}
        </main>
      </div>
    </div>
  )
}
