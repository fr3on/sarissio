import { useEffect, useState } from "react"
import { Label, Seg } from "@/components/bits"
import { AgentGrid } from "@/components/AgentGrid"
import { ConfigCards } from "@/components/ConfigCards"
import { Group, Mono, Row } from "@/components/Panel"
import { gb, k } from "@/lib/format"
import { remote, type Settings as Values, type Status, type Sample } from "@/lib/studio"
import { Import } from "./Import"
import { SyncChats } from "./SyncChats"
import { Updates } from "./Updates"
import type { Session } from "@/lib/api"
import type { Theme, Ui } from "@/App"

const SECTIONS = [["engine", "Engine"], ["memory", "GPUs & Memory"], ["network", "Network"], ["import", "Sync & Import"], ["versions", "Updates"], ["config", "Config File"]] as const
export type Section = (typeof SECTIONS)[number][0]

// What the gateway passes on to the engine; the rest it refuses.
const APIS = [
  ["OpenAI Chat Completions", "/v1/chat/completions", "Streaming, tool calls, images with the vision model", true],
  ["OpenAI Completions", "/v1/completions", "Plain text completion", true],
  ["OpenAI Responses", "/v1/responses", "Codex", true],
  ["Anthropic Messages", "/v1/messages", "Claude Code and other Anthropic clients", true],
  ["Token counts", "/v1/messages/count_tokens", "Size of a request before sending it; chat has /v1/chat/completions/input_tokens", true],
  ["Models", "/v1/models", "What is being served", true],
  ["Embeddings", "/v1/embeddings", "Needs an embedding model; a chat model refuses it", true],
  ["Decision model", "/v1/systemone", "Questions for the second model, when one is loaded", true],
  ["Health and metrics", "/health", "Also /metrics for Prometheus", true],
] as const

const NAMES: Record<keyof Values, string> = { model: "model", cache: "cache precision", guess: "guess-ahead", split: "split mode", spare: "room for chats",  context: "context", seqs: "agents", headroom: "memory free", threshold: "cleanup", listen: "address", timeout: "timeout", keepalive: "heartbeat", auth: "API key", second: "decision model" }
const shown = (key: keyof Values, v: Values[keyof Values]) =>
  key === "context" ? k(v as number) : key === "threshold" ? `${Math.round((v as number) * 100)}%` : key === "headroom" ? `${v} MiB` : key === "timeout" || key === "keepalive" ? `${v}s` : key === "auth" ? (v ? "on" : "off") : String(v)

type Config = { engine: string; gateway: string; files: string[]; memory?: { weights: number | null; kv: number | null }; error?: string }

type Hardware = { machine: string; card: string; link: string; processor: string; memory: string; system: string; kernel: string; rocm: string; bios: string; error?: string }

const SPLITS = [
  { id: "pool", name: "One big model", help: "The cards hold one model together. More room for chats and bigger models.", parts: ["model ½", "model ½"] },
  { id: "each", name: "One model each", help: "The second model gets its own card, and the first keeps a full one.", parts: ["writer", "decider"] },
  { id: "one", name: "One card only", help: "The other card is left for something else.", parts: ["model", "off"] },
]

/** The card memory a loaded model holds. */
function share(status: Status, id: "qwen4" | "d1") {
  const bytes = status.engine?.vram?.[id]
  return bytes ? `${gb(bytes)} GB on the card` : "Not loaded"
}

/** One card: a writer alone, or with a decision model beside it. */
function OneCard({ status, second, set }: { status: Status; second: string; set: (second: string) => void }) {
  const decider = status.models.find((m) => m.task === "decision")
  const choices = [
    { on: !second, name: "One model", help: "The writer gets the whole card.", parts: [["writer", 1]] as const, why: "", pick: "" },
    { on: !!second, name: "Two models, one card", help: "A decision model answers yes/no and choice questions beside the writer.", parts: [["writer", 3], ["decider", 1]] as const, why: decider ? "" : "Download a decision model first.", pick: second || (decider?.file ?? "") },
  ]
  return (
    <div className="p-5">
      <div className="text-[13px] font-medium">How the card is used</div>
      <div className="text-[11.5px] mt-0.5" style={{ color: "var(--ink-mut)" }}>A second card would let models be split between them.</div>
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 mt-3">
        {choices.map((c) => <Choice key={c.name} on={c.on} name={c.name} why={c.why} help={c.help} parts={c.parts} pick={() => set(c.pick)} />)}
      </div>
    </div>
  )
}

function Choice({ on, name, help, why, parts, pick }: { on: boolean; name: string; help: string; why: string; parts: readonly (readonly [string, number])[]; pick: () => void }) {
  return (
    <button type="button" aria-pressed={on} disabled={!!why} onClick={pick} className="text-left p-3 rounded-[9px] b-all cursor-pointer disabled:cursor-default"
      style={{ background: "var(--bg-canvas)", color: "var(--ink)", opacity: why ? 0.45 : 1, boxShadow: on ? "inset 0 0 0 1.5px var(--ink)" : undefined }}>
      <span className="flex gap-1 mb-2" aria-hidden="true">
        {parts.map(([part, size], i) => <span key={i} className="h-[30px] rounded-[5px] grid place-items-center mono text-[10.5px]" style={{ flex: size, background: part === "off" ? "var(--bg-subtle)" : "var(--bg-hover)" }}>{part}</span>)}
      </span>
      <span className="block text-[12.5px] font-medium">{name}</span>
      <span className="block text-[11.5px] leading-snug mt-0.5" style={{ color: "var(--ink-mut)" }}>{why || help}</span>
    </button>
  )
}

/** How two or more cards work together, as a choice of pictures. */
function SplitMode({ cards, second, value, set }: { cards: number; second: boolean; value: string; set: (split: string) => void }) {
  return (
    <div className="p-5">
      <div className="text-[13px] font-medium">Split mode</div>
      <div className="text-[11.5px] mt-0.5" style={{ color: "var(--ink-mut)" }}>How your {cards} cards share the work.</div>
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 mt-3">
        {SPLITS.map((m) => <Choice key={m.id} on={value === m.id} name={m.name} help={m.help} why={m.id === "each" && !second ? "Add a second model to the mix first." : ""}
          parts={m.parts.map((part) => [part, 1] as const)} pick={() => set(m.id)} />)}
      </div>
    </div>
  )
}

/** The token model downloads use. The server never sends it back. */
function HubToken({ ui }: { ui: Ui }) {
  const [saved, setSaved] = useState<boolean | null>(null)
  const [token, setToken] = useState("")
  const [busy, setBusy] = useState(false)
  useEffect(() => void remote<{ set?: boolean }>("token").then((r) => setSaved(!!r.set)), [])
  async function send(change: { do: "set"; token: string } | { do: "clear" }) {
    setBusy(true)
    const r = await remote<{ set?: boolean; name?: string; error?: string }>("token", change)
    setBusy(false)
    if (r.error) return ui.toast(r.error)
    setSaved(!!r.set)
    setToken("")
    ui.toast(r.set ? `Token saved for ${r.name}` : "Token removed")
  }
  return (
    <Row title="Hugging Face token" help={saved ? "Saved. Model downloads use it." : "Optional. Downloads use it; a read token is enough."}>
      <input type="password" className="mono w-[190px]" value={token} onChange={(e) => setToken(e.target.value)} autoComplete="off"
        placeholder={saved ? "replace the saved token" : "hf_..."} aria-label="Hugging Face token" />
      <button className="btn btn-sm" disabled={busy || !token.trim()} onClick={() => send({ do: "set", token })}>Save</button>
      {saved && <button className="btn btn-sm" disabled={busy} onClick={() => send({ do: "clear" })}>Remove</button>}
    </Row>
  )
}

/** A key for each person or device, so that one can be revoked and the history says who asked. */
function DeviceKeys({ ui }: { ui: Ui }) {
  const [names, setNames] = useState<string[]>([])
  const [name, setName] = useState("")
  const [made, setMade] = useState("") // shown once, right after it is made
  const [busy, setBusy] = useState(false)

  const send = async (args: { do: string; name?: string }) => {
    setBusy(true)
    const reply = await remote<{ names?: string[]; key?: string }>("keys", args)
    setBusy(false)
    if (reply.error) return ui.toast(reply.error)
    setNames(reply.names ?? [])
    setMade(reply.key ?? "")
    if (args.do === "add") setName("")
  }
  useEffect(() => {
    send({ do: "list" })
  }, [])

  return (
    <>
      <Row title="Device keys" help="One for each person or device. Their name is kept with each request.">
        <input type="text" className="w-[160px]" value={name} maxLength={32} onChange={(e) => setName(e.target.value)} placeholder="e.g. laptop" aria-label="Name for a new key" />
        <button className="btn btn-sm" disabled={busy || !name.trim()} onClick={() => send({ do: "add", name: name.trim() })}>Make key</button>
      </Row>
      {made && (
        <Row title="New key" help="Copy it now: it is not shown again.">
          <button className="btn btn-sm mono" onClick={() => ui.copy(made, "Copied the key")}>{made}</button>
        </Row>
      )}
      {names.map((n) => (
        <Row key={n} title={n}>
          <button className="btn btn-sm" disabled={busy} onClick={() => send({ do: "remove", name: n })}>Revoke</button>
        </Row>
      ))}
    </>
  )
}

/** What these counts gave on one R9700 with this model, in short requests: speed per agent and context shared. */
const MEASURED: Record<string, Record<number, [number, string]>> = {
  "qwen4-35b-a3b-q4.rad": { 16: [52, "794k"], 20: [46, "746k"], 24: [42, "698k"], 32: [35, "602k"] },
}

/** A number set with a stepper, or from four cards that say what each choice means. */
function Choices({ title, help, value, shown, min, max, step, picks, note, foot, set }: { title: string; help: string; value: number; shown: (n: number) => string; min: number; max: number; step: number; picks: number[]; note: (n: number) => React.ReactNode; foot?: string; set: (n: number) => void }) {
  const to = (n: number) => set(Math.min(max, Math.max(min, n)))
  return (
    <div className="px-5 py-4">
      <div className="flex items-center justify-between gap-4 flex-wrap">
        <div className="min-w-[180px] flex-1">
          <div className="text-[13px] font-medium">{title}</div>
          <div className="text-[12px] mt-0.5" style={{ color: "var(--ink-mut)" }}>{help}</div>
        </div>
        <div className="flex items-center rounded-[8px] b-all">
          <button className="px-3 py-1.5 cursor-pointer" aria-label={`${title}: less`} disabled={value <= min} onClick={() => to(value - step)}>−</button>
          <span className="mono text-[14px] font-semibold min-w-[48px] px-1 text-center b-l b-r" aria-live="polite">{shown(value)}</span>
          <button className="px-3 py-1.5 cursor-pointer" aria-label={`${title}: more`} disabled={value >= max} onClick={() => to(value + step)}>+</button>
        </div>
      </div>
      <div className="grid grid-cols-4 gap-2 mt-3">
        {picks.map((n) => (
          <button key={n} aria-pressed={value === n} onClick={() => set(n)} className="rounded-[10px] b-all px-3 py-2.5 text-left cursor-pointer" style={value === n ? { borderColor: "var(--ink)", boxShadow: "0 0 0 1px var(--ink)" } : undefined}>
            <span className="block mono text-[22px] font-semibold leading-tight">{shown(n)}</span>
            <span className="block text-[11.5px]" style={{ color: "var(--ink-mut)" }}>{note(n)}</span>
          </button>
        ))}
      </div>
      {foot && <div className="text-[11px] mt-2" style={{ color: "var(--ink-mut)" }}>{foot}</div>}
    </div>
  )
}

function AgentsAtOnce({ value, model, pool, set }: { value: number; model: string; pool: number; set: (seqs: number) => void }) {
  const measured = MEASURED[model]
  return <Choices title="Agents at once" help="More agents, less context and speed for each. Above 16, a big model may not fit; the change is then undone."
    value={value} shown={String} min={1} max={32} step={1} picks={[16, 20, 24, 32]} set={set}
    note={(n) => measured ? <>{measured[n][0]} tok/s each<br />{measured[n][1]} shared</> : pool ? `about ${k(pool / n)} each` : "not measured"}
    foot={measured && "Measured on one Radeon AI PRO R9700 with this model, in short requests."} />
}

export function Settings(props: { session: Session; status: Status; ui: Ui; theme: Theme; setTheme: (t: Theme) => void; section: Section; onImported: () => void; samples: Sample[] }) {
  const { session, status, ui, theme, setTheme, section, onImported } = props
  const current = status.settings
  const [draft, setDraft] = useState<Partial<Values>>({})
  const [config, setConfig] = useState<Config | null>(null)
  const [rehearse, setRehearse] = useState(false)
  const [apiKey, setApiKey] = useState("")
  const value = { ...current, ...draft }
  const changes = Object.fromEntries(Object.entries(draft).filter(([key, v]) => v !== current[key as keyof Values])) as Partial<Values>
  const changed = Object.keys(changes) as (keyof Values)[]
  const set = (part: Partial<Values>) => setDraft({ ...draft, ...part })
  const applied = JSON.stringify(current) // the object is new on every poll
  useEffect(() => void remote<Config>("config").then(setConfig), [applied])
  const [hardware, setHardware] = useState<Hardware | null>(null)
  useEffect(() => void remote<Hardware>("hardware").then(setHardware), [])
  useEffect(() => setApiKey(""), [applied])

  const pool = status.engine?.kv_tokens_total ?? 0
  const dot = (id: Section) => (id === "engine" && changed.length ? "var(--warn)" : id === "network" && status.password ? "var(--ok)" : "")
  const pill = (id: Section) => (id === "memory" ? "1×" : "")
  const card = status.gpu ? status.gpu.total / 2 ** 30 : 0
  const weights = config?.memory?.weights ?? null
  const cache = config?.memory?.kv ?? null
  const rest = weights !== null && cache !== null && card ? Math.max(0, card - weights - cache) : null
  const disk = status.disk ? `${(status.disk.free / 2 ** 40).toFixed(1)} of ${(status.disk.total / 2 ** 40).toFixed(1)} TiB` : ""
  const parts: [string, string][] = !hardware || hardware.error ? [] : ([
    ["Machine", hardware.machine],
    ["Graphics card", hardware.card],
    ["Graphics memory", card ? `${card.toFixed(1)} GiB` : ""],
    ["Card link", hardware.link],
    ["Processor", hardware.processor],
    ["Memory", hardware.memory],
    ["Disk free", disk],
    ["System", [hardware.system, hardware.kernel && `kernel ${hardware.kernel}`].filter(Boolean).join(", ")],
    ["ROCm", hardware.rocm],
    ["BIOS", hardware.bios],
  ] as [string, string][]).filter(([, v]) => v)
  async function reveal() {
    const r = await remote<{ key: string }>("key")
    if (r.error) return ui.toast(r.error)
    setApiKey(r.key)
    ui.copy(r.key, "API key copied")
  }

  return (
    <div className="flex flex-col min-h-full" style={{ background: "var(--bg-shell)" }}>
      <div className="px-7 pt-6 b-b" style={{ background: "var(--bg-canvas)" }}>
        <div className="flex items-end justify-between gap-4 flex-wrap mb-4">
          <div>
            <h1 className="text-[20px] font-semibold tracking-[-0.025em] m-0">Settings</h1>
            <p className="text-[12.5px] mt-0.5 mb-0" style={{ color: "var(--ink-mut)" }}>Applying an engine change restarts it for about a minute, and undoes it if the model cannot answer.</p>
          </div>
          <a href="/setup" className="btn btn-sm">Setup wizard</a>
        </div>
        <nav className="flex items-center gap-1 overflow-x-auto" aria-label="Settings sections">
          {SECTIONS.map(([id, name]) => (
            <a key={id} href={id === "engine" ? "/settings" : `/settings/${id}`} aria-current={section === id ? "page" : undefined}
              className="px-3 pb-2.5 pt-1 text-[12.5px] whitespace-nowrap inline-flex items-center gap-2"
              style={{ borderBottom: `2px solid ${section === id ? "var(--ink)" : "transparent"}`, color: section === id ? "var(--ink)" : "var(--ink-mut)", fontWeight: section === id ? 600 : 500 }}>
              {name}
              {dot(id) && <span className="dot" style={{ width: 6, height: 6, background: dot(id) }} />}
              {pill(id) && <span className="mono text-[10px] px-1.5 rounded" style={{ background: "var(--bg-hover)", color: "var(--ink-sec)" }}>{pill(id)}</span>}
            </a>
          ))}
        </nav>
      </div>

      <div className="flex-1 grid grid-cols-1 xl:grid-cols-12">
        <div className="xl:col-span-8 px-7 py-6 min-w-0 b-b xl:border-b-0 xl:border-r">
          {/* Every section stays mounted, so edits survive moving between them. */}
          <div hidden={section !== "engine"} className="space-y-5">
            <Group title="Serving" help="How the engine shares the card. A change restarts it.">
              <AgentsAtOnce value={value.seqs} model={String(value.model)} pool={pool} set={(seqs) => set({ seqs })} />
              <Row title="Largest request" help="The longest one chat can grow. A model trained on less keeps its own limit.">
                <Seg value={value.context} onChange={(context) => set({ context })} options={[[65536, "64k"], [131072, "128k"], [262144, "256k"], [524288, "512k"]]} />
              </Row>
              <Row title="Cache precision" help="bf16 is more exact and takes about twice the cache memory.">
                <Seg value={value.cache} onChange={(cache) => set({ cache })} options={[["i8", "i8"], ["bf16", "bf16"]]} />
              </Row>
              <Row title="Guess-ahead tokens" help={value.guess < 0 ? "The engine chooses. Guessing can speed up repeated text, such as code edits." : "Can speed up repeated text, such as code edits. 0 turns it off. Inkling-2 needs 7."}>
                <Seg value={value.guess} onChange={(guess) => set({ guess })} options={[[0, "Off"], [2, "2"], [4, "4"], [7, "7"], [8, "8"]]} />
              </Row>
            </Group>
            <Group title="Lifecycle & appearance" help="Cleanup, startup and the look of this app.">
              <Choices title="Clean old chat content" help="Past this much of the context, old thinking and repeated tool output are removed."
                value={Math.round(value.threshold * 100)} shown={(n) => `${n}%`} min={20} max={100} step={5} picks={[25, 40, 60, 100]} set={(n) => set({ threshold: n / 100 })}
                note={(n) => n === 100 ? "only when full" : `after ${k((value.context * n) / 100)} in a chat`} />
              <Row title="Appearance" help="Light, dark, or match your system.">
                <Seg value={theme} onChange={setTheme} options={[["light", "Light"], ["dark", "Dark"], ["system", "System"]]} />
              </Row>
              <Row title="Start at boot" help="Start the server when the machine starts. Saved at once.">
                <label className="switch">
                  <input type="checkbox" aria-label="Start at boot" checked={status.services.engine.boot && status.services.gateway.boot}
                    onChange={async (e) => ui.toast((await remote("boot", { on: e.target.checked })).error ?? "Saved")} />
                  <span className="switch-track"><span className="switch-knob" /></span>
                </label>
              </Row>
            </Group>
          </div>

          <div hidden={section !== "memory"} className="space-y-5">
            <Group title="Cluster devices" help="One GPU detected. Splitting and balance appear with a second card.">
              <Row title="Radeon AI PRO R9700" help={status.gpu ? `${gb(status.gpu.used)} of ${gb(status.gpu.total)} GB in use. The engine reserves it all.` : "No reading."}>
                <label className="switch" title="The only card cannot be switched off"><input type="checkbox" checked disabled readOnly aria-label="Use this card" /><span className="switch-track" style={{ opacity: 0.6 }}><span className="switch-knob" /></span></label>
                <Mono>{status.gpu ? `${status.gpu.busy}% · ${status.gpu.temp}°C · ${status.gpu.watts}W` : "no reading"}</Mono>
              </Row>
            </Group>
            <Group title="Partitioning & headroom" help="How the card is shared.">
              {(status.cards ?? 1) < 2
                ? <OneCard status={status} second={value.second} set={(second) => set({ second })} />
                : <SplitMode second={!!value.second} cards={status.cards ?? 1} value={value.split} set={(split) => set({ split })} />}
              {value.second && value.split !== "each" && <>
                <Row title={`Writer · ${value.model.replace(/\.rad$/, "")}`} help="Agents chat with this one."><Mono>{share(status, "qwen4")}</Mono></Row>
                <Row title="Room for chats" help="Automatic gives the writer the memory the card has spare.">
                  <Seg value={value.spare ? "auto" : "one"} onChange={(v) => set({ spare: v === "auto" })} options={[["auto", "Automatic"], ["one", "Only one full chat"]]} />
                </Row>
                <Row title="Decision model" help={`Answers on /v1/systemone. ${share(status, "d1")}`}>
                  <select className="mono" aria-label="Decision model" value={value.second} onChange={(e) => set({ second: e.target.value })}>
                    {status.models.filter((m) => m.task === "decision").map((m) => <option key={m.file} value={m.file}>{m.file.replace(/\.rad$/, "")}</option>)}
                  </select>
                  <button type="button" className="btn btn-sm" onClick={() => set({ second: "" })}>Remove</button>
                </Row>
              </>}
              <Row title="GPU memory left free" help="96 to 4096 MiB. Too little can make the engine fail; a failed change is undone.">
                <input type="number" className="mono w-[90px]" min={96} max={4096} value={value.headroom} onChange={(e) => set({ headroom: Number(e.target.value) })} aria-label="Memory left free" />
                <span className="mono text-[11.5px]" style={{ color: "var(--ink-mut)" }}>MiB</span>
              </Row>
              <Row title="Token pool" help="Shared by all agents, including chats kept for later."><Mono>{pool ? `${k(pool)} tokens` : "no reading"}</Mono></Row>
              <Row title="Pool per slot" help={`The pool divided by ${current.seqs} slots.`}><Mono>{pool ? `${k(pool / current.seqs)} tokens` : "no reading"}</Mono></Row>
            </Group>
          </div>

          <div hidden={section !== "network"} className="space-y-5">
            <Group title="API endpoint" help="The gateway coding agents connect to.">
              <Row title="Listen address" help="An address of this machine and a port. Agents must be given the same one.">
                <input type="text" className="mono w-[210px]" value={value.listen} onChange={(e) => set({ listen: e.target.value })} aria-label="Listen address" />
                <button className="btn btn-sm" onClick={() => ui.copy(`http://${status.address}`)}>Copy</button>
              </Row>
              <Row title="Request timeout" help="Seconds before the gateway drops a client that stopped taking the answer (30 to 900).">
                <input type="number" className="mono w-[82px]" min={30} max={900} step={10} value={value.timeout} onChange={(e) => set({ timeout: Number(e.target.value) })} aria-label="Request timeout" />
                <span className="mono text-[11.5px]" style={{ color: "var(--ink-mut)" }}>s</span>
              </Row>
              <Row title="Keepalive heartbeat" help="Seconds between signs of life while a request waits (1 to 60). Restarts the engine.">
                <input type="number" className="mono w-[68px]" min={1} max={60} value={value.keepalive} onChange={(e) => set({ keepalive: Number(e.target.value) })} aria-label="Heartbeat" />
                <span className="mono text-[11.5px]" style={{ color: "var(--ink-mut)" }}>s</span>
              </Row>
              <Row title="Require API key" help="Agents without it are refused. While off, anyone on your network can use the model.">
                {status.password && <button className="btn btn-sm mono" onClick={reveal}>{apiKey || "Show and copy key"}</button>}
                <label className="switch"><input type="checkbox" aria-label="Require API key" checked={value.auth} onChange={(e) => set({ auth: e.target.checked })} /><span className="switch-track"><span className="switch-knob" /></span></label>
              </Row>
              {current.auth && <DeviceKeys ui={ui} />}
            </Group>
            <Group title="API compatibility" help="Click a supported path to copy the full address.">
              {APIS.map(([name, path, note, works]) => (
                <Row key={path} title={name} help={note}>
                  <span className="mono text-[10px] px-1.5 py-[1px] rounded-full" style={{ color: works ? "var(--ok)" : "var(--ink-mut)", background: works ? "var(--ok-soft)" : "var(--bg-hover)" }}>{works ? "supported" : "not supported"}</span>
                  <button className="btn btn-sm mono text-[11px]" disabled={!works} onClick={() => ui.copy(`http://${status.address}${path}`)}>{path}</button>
                </Row>
              ))}
            </Group>
            <Group title="Credentials" help="Kept on the server, readable by its user only.">
              <HubToken ui={ui} />
            </Group>
            <Group title="Connect coding agents" help="Ready-to-copy setup for this server.">
              <div className="px-5 py-4"><AgentGrid status={status} copy={ui.copy} /></div>
            </Group>
          </div>

          <div hidden={section !== "import"} className="space-y-5">
            <SyncChats onChange={onImported} />
            {!session.server && (
              <details>
                <summary className="text-[13px] font-semibold cursor-pointer mb-3">For agents on this computer</summary>
                <Group title="Import chats" help="What agents here find with `sarissio mcp`; the Search and Shared Pool pages show the server's chats instead. Nothing here goes to the server. opencode chats are read live; Claude Code chats are copied into a private index, with keys removed by pattern (it can miss some).">
                  <div className="px-5 py-4"><Import onChange={onImported} /></div>
                </Group>
              </details>
            )}
          </div>

          <div hidden={section !== "versions"} className="space-y-5">
            {section === "versions" && <Updates status={status} />}
          </div>

          <div hidden={section !== "config"} className="space-y-5">
            {config?.error && <div style={{ color: "var(--err)" }}>{config.error}</div>}
            {config && !config.error && [config.engine, config.gateway].map((text, i) => (
              <Group key={i} title={config.files[i].split("/").pop() ?? ""} help={config.files[i]}
                footer={<><span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>as on the server now</span><button className="btn btn-sm" onClick={() => ui.copy(text, "Copied")}>Copy</button></>}>
                <pre className="m-0 p-5 mono text-[11.5px] leading-[1.7] overflow-x-auto" style={{ color: "var(--ink-sec)" }}>{text}</pre>
              </Group>
            ))}
          </div>
        </div>

        <aside className="xl:col-span-4 px-5 py-6 min-w-0 flex flex-col gap-2.5" style={{ background: "var(--bg-subtle)" }}>
          <ConfigCards
            host={status.host}
            samples={props.samples}
            graphics={status.gpu?.busy ?? null}
            model={String(value.model)}
            edited={"model" in changes}
            pending={changed.length}
            tiles={[["context", k(value.context), "context" in changes], ["agents at once", String(value.seqs), "seqs" in changes], ["tokens each", pool ? k(pool / current.seqs) : "—"]]}
            memory={{ total: card || 0, parts: rest === null ? null : [["Model", weights!, "var(--accent)"], ["Token cache", cache!, "var(--ok)"], ["Buffers & free", rest, "var(--warn)"]] }}
            server={[["Token pool", pool ? k(pool) : "—"], ["Active GPUs", "1× R9700"], ["Split mode", (status.cards ?? 1) < 2 ? "single card" : SPLITS.find((m) => m.id === value.split)?.name ?? "automatic", "split" in changes], ["Memory left free", `${value.headroom} MiB`, "headroom" in changes], ["Listen address", value.listen, "listen" in changes], ["API key", value.auth ? "required" : "off", "auth" in changes]]}
            hardware={parts}
          />
          <div className="pt-4 b-t flex flex-col gap-2.5">
            <Label>Config & tools</Label>
            <div className="text-[12px]" style={{ color: changed.length ? "var(--warn)" : "var(--ink-mut)" }}>
              {changed.length ? `Pending: ${changed.map((key) => `${NAMES[key]} ${shown(key, changes[key]!)}`).join(" · ")}` : "All values match the running server."}
            </div>
            <div className="flex items-center gap-2 flex-wrap">
              <a className="btn btn-sm" href="/settings/config">View config files</a>
              <button className="btn btn-sm" disabled={!config || !!config.error} onClick={() => ui.copy(`${config!.engine}\n\n${config!.gateway}`, "Config copied")}>Copy config</button>
            </div>
          </div>
        </aside>
      </div>

      {(changed.length > 0 || rehearse || ["engine", "memory", "network"].includes(section)) && (
        <div className="sticky bottom-0 px-7 py-3 b-t flex items-center justify-between gap-4 flex-wrap" style={{ background: "var(--bg-canvas)" }}>
          <span className="flex items-center gap-3 flex-wrap">
            <label className="flex items-center gap-2 text-[12px] cursor-pointer" style={{ color: "var(--ink-sec)" }}>
              <input type="checkbox" checked={rehearse} onChange={(e) => setRehearse(e.target.checked)} />
              Simulate failed health check (rollback test)
            </label>
          {changed.length ? (
            <span className="mono text-[10.5px] px-2 py-0.5 rounded-full" style={{ color: "var(--warn)", background: "var(--warn-soft)" }}>
              {changed.map((key) => `${NAMES[key]}: ${shown(key, current[key])} → ${shown(key, changes[key]!)}`).join(" · ")}
            </span>
          ) : (
            <span className="mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>All changes saved</span>
          )}
          </span>
          <span className="flex gap-2 ml-auto">
            <button className="btn btn-sm" disabled={!changed.length} onClick={() => setDraft({})}>Revert</button>
            <button className="btn btn-sm btn-primary" disabled={(!changed.length && !rehearse)} onClick={() => ui.apply(changes, rehearse ? "Rehearse a failed change?" : "Apply these settings?", () => setDraft({}), rehearse)}>
              {!rehearse && changed.length && changed.every((key) => key === "threshold") ? "Apply" : "Apply & Restart"}
            </button>
          </span>
        </div>
      )}
    </div>
  )
}
