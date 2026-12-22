import { useEffect, useState, type ReactNode } from "react"
import { Label, Seg } from "@/components/bits"
import { AgentGrid } from "@/components/AgentGrid"
import { gb, k } from "@/lib/format"
import { remote, type Settings as Values, type Status } from "@/lib/studio"
import { Import } from "./Import"
import { SyncChats } from "./SyncChats"
import type { Session } from "@/lib/api"
import { gigabytes, vision } from "./Models"
import type { Theme, Ui } from "@/App"

const SECTIONS = [["engine", "Engine"], ["memory", "GPUs & Memory"], ["network", "Network"], ["import", "Sync & Import"], ["versions", "Updates"], ["config", "Config File"]] as const
export type Section = (typeof SECTIONS)[number][0]

// What the gateway passes on to the engine; the rest it refuses.
const APIS = [
  ["OpenAI Chat Completions", "/v1/chat/completions", "Streaming, tool calls, images with the vision model", true],
  ["OpenAI Completions", "/v1/completions", "Plain text completion", true],
  ["Anthropic Messages", "/v1/messages", "Claude Code and other Anthropic clients", true],
  ["Token counts", "/v1/messages/count_tokens", "Size of a request before sending it", true],
  ["Models and embeddings", "/v1/models", "What is being served; also /v1/embeddings", true],
  ["Health and metrics", "/health", "Also /metrics for Prometheus", true],
  ["OpenAI Responses API", "/v1/responses", "What Codex CLI uses: the gateway does not pass it on", false],
  ["Ollama native API", "/api/chat", "Not served", false],
] as const

const NAMES: Record<keyof Values, string> = { model: "model", context: "context", seqs: "agents", headroom: "memory free", threshold: "cleanup", listen: "address", timeout: "timeout", keepalive: "heartbeat", auth: "API key" }
const shown = (key: keyof Values, v: Values[keyof Values]) =>
  key === "context" ? k(v as number) : key === "threshold" ? `${Math.round((v as number) * 100)}%` : key === "headroom" ? `${v} MiB` : key === "timeout" || key === "keepalive" ? `${v}s` : key === "auth" ? (v ? "on" : "off") : String(v)

type Config = { engine: string; gateway: string; files: string[]; memory?: { weights: number | null; kv: number | null }; error?: string }

function Group({ title, help, footer, children }: { title: string; help?: string; footer?: ReactNode; children: ReactNode }) {
  return (
    <section className="rounded-[10px] b-all overflow-hidden" style={{ background: "var(--bg-canvas)" }}>
      <div className="px-5 py-4 b-b" style={{ background: "var(--bg-subtle)" }}>
        <h2 className="text-[14px] font-semibold tracking-[-0.015em] m-0">{title}</h2>
        {help && <p className="text-[12px] mt-0.5 mb-0" style={{ color: "var(--ink-mut)" }}>{help}</p>}
      </div>
      <div className="divide-y">{children}</div>
      {footer && <div className="px-5 py-3 b-t flex items-center justify-between gap-3 flex-wrap text-[12px]" style={{ background: "var(--bg-subtle)" }}>{footer}</div>}
    </section>
  )
}

function Row({ title, help, children }: { title: string; help?: string; children: ReactNode }) {
  return (
    <div className="px-5 py-4 flex items-center justify-between gap-4 flex-wrap">
      <div className="min-w-[180px] flex-1">
        <div className="text-[13px] font-medium">{title}</div>
        {help && <div className="text-[12px] mt-0.5" style={{ color: "var(--ink-mut)" }}>{help}</div>}
      </div>
      <div className="flex items-center gap-2 flex-wrap">{children}</div>
    </div>
  )
}

const Mono = ({ children }: { children: ReactNode }) => <span className="mono text-[12px]">{children}</span>

export function Settings(props: { session: Session; status: Status; ui: Ui; theme: Theme; setTheme: (t: Theme) => void; section: Section; onImported: () => void }) {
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
  useEffect(() => setApiKey(""), [applied])

  const pool = status.engine?.kv_tokens_total ?? 0
  const dot = (id: Section) => (id === "engine" && changed.length ? "var(--warn)" : id === "network" && status.password ? "var(--ok)" : "")
  const pill = (id: Section) => (id === "memory" ? "1×" : "")
  const card = status.gpu ? status.gpu.total / 2 ** 30 : 0
  const weights = config?.memory?.weights ?? null
  const cache = config?.memory?.kv ?? null
  const rest = weights !== null && cache !== null && card ? Math.max(0, card - weights - cache) : null
  const summary: [string, string, boolean][] = [
    ["Model", value.model, "model" in changes],
    ["Context limit", `${k(value.context)} tokens`, "context" in changes],
    ["Agents at once", `${value.seqs} slots`, "seqs" in changes],
    ["Token pool", pool ? `${k(pool)} (${k(pool / current.seqs)}/agent)` : "—", false],
    ["Active GPUs", "1× R9700", false],
    ["Split mode", "single card", false],
    ["Memory left free", `${value.headroom} MiB`, "headroom" in changes],
    ["Listen address", value.listen, "listen" in changes],
    ["API key", value.auth ? "required" : "off", "auth" in changes],
  ]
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
            <Group title="Default checkpoint" help="Loaded into GPU memory when the server starts."
              footer={<><span style={{ color: "var(--ink-mut)" }}>What is on the server</span><a href="/models" className="btn btn-sm">Open Models</a></>}>
              {status.models.map((m) => (
                <label key={m.file} className={`px-5 py-3.5 flex items-center justify-between gap-4 cursor-pointer row-hover ${value.model === m.file ? "row-selected" : ""}`}>
                  <span className="flex items-center gap-3 min-w-0">
                    <input type="radio" name="model" checked={value.model === m.file} onChange={() => set({ model: m.file })} />
                    <span className="min-w-0">
                      <span className="mono text-[12px] font-medium block truncate">{m.file}</span>
                      <span className="text-[11.5px] block" style={{ color: "var(--ink-mut)" }}>{vision(m) ? "With images (vision weights)" : "Text only"}</span>
                    </span>
                  </span>
                  <span className="mono text-[11.5px]" style={{ color: "var(--ink-sec)" }}>{gigabytes(m.bytes)}</span>
                </label>
              ))}
              <Row title="Context size" help="Largest window one agent can use.">
                <Seg value={value.context} onChange={(context) => set({ context })} options={[[65536, "64k"], [131072, "128k"], [262144, "256k"]]} />
              </Row>
              <Row title="Agents at once" help="Parallel slots (1 to 16); more wait in line.">
                <input type="range" min={1} max={16} value={value.seqs} onChange={(e) => set({ seqs: Number(e.target.value) })} aria-label="Agents at once" className="w-[160px]" />
                <span className="mono font-medium w-[26px] text-right">{value.seqs}</span>
              </Row>
            </Group>

            <Group title="Lifecycle & appearance" help="Cleanup, startup and the look of this app.">
              <Row title="Clean old chat content" help="Past this much of the context, old thinking and repeated tool output are removed.">
                <input type="range" min={20} max={100} step={5} value={Math.round(value.threshold * 100)} onChange={(e) => set({ threshold: Number(e.target.value) / 100 })} aria-label="Cleanup threshold" className="w-[160px]" />
                <span className="mono w-[38px] text-right">{Math.round(value.threshold * 100)}%</span>
              </Row>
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
              <Row title="Split mode & balance" help="Needs two or more GPUs."><Mono>single card</Mono></Row>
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
            </Group>
            <Group title="API compatibility" help="Click a supported path to copy the full address.">
              {APIS.map(([name, path, note, works]) => (
                <Row key={path} title={name} help={note}>
                  <span className="mono text-[10px] px-1.5 py-[1px] rounded-full" style={{ color: works ? "var(--ok)" : "var(--ink-mut)", background: works ? "var(--ok-soft)" : "var(--bg-hover)" }}>{works ? "supported" : "not supported"}</span>
                  <button className="btn btn-sm mono text-[11px]" disabled={!works} onClick={() => ui.copy(`http://${status.address}${path}`)}>{path}</button>
                </Row>
              ))}
            </Group>
            <Group title="Credentials" help="Secrets the server would need.">
              <Row title="Hugging Face token" help="Not used yet: this app cannot download models, so it asks for no token.">
                <input type="password" className="mono w-[190px]" disabled placeholder="comes with model downloads" aria-label="Hugging Face token" />
              </Row>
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
            <Group title="Software update" help="There is no release source yet, so nothing is checked or installed from here."
              footer={<><span style={{ color: "var(--ink-mut)" }}>New versions are installed with the deploy scripts.</span><button className="btn btn-sm" disabled>Check for updates</button></>}>
              <Row title="Engine" help="Radiance"><Mono>{status.engine?.version ?? "not running"}</Mono></Row>
              <Row title="Gateway"><Mono>{status.versions?.gateway ?? "unknown"}</Mono></Row>
              <Row title="This app"><Mono>0.1.0</Mono></Row>
            </Group>
            <Group title="Update policy" help="Available once releases are published somewhere.">
              <Row title="Release channel"><div className="seg" style={{ opacity: 0.5 }}><button disabled className="active">Stable</button><button disabled>Beta</button></div></Row>
              <Row title="Check automatically"><label className="switch"><input type="checkbox" disabled aria-label="Check automatically" /><span className="switch-track" style={{ opacity: 0.45 }}><span className="switch-knob" /></span></label></Row>
              <Row title="Keep rollback copy" help="The deploy scripts always keep the previous program beside the new one."><Mono>always</Mono></Row>
            </Group>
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

        <aside className="xl:col-span-4 px-7 py-6 min-w-0 flex flex-col gap-6" style={{ background: "var(--bg-subtle)" }}>
          <div>
            <div className="flex items-center justify-between mb-2">
              <Label>Effective config</Label>
              <span className="mono text-[10.5px]" style={{ color: changed.length ? "var(--warn)" : "var(--ok)" }}>{changed.length ? `${changed.length} unsaved` : "in sync"}</span>
            </div>
            <div className="divide-y b-t b-b">
              {summary.map(([name, v, edited]) => (
                <div key={name} className="flex items-center justify-between gap-3 py-2 text-[12px]">
                  <span style={{ color: "var(--ink-mut)" }}>{name}</span>
                  <span className="mono text-right truncate max-w-[65%]" style={{ color: edited ? "var(--warn)" : "var(--ink)", fontWeight: edited ? 600 : 400 }}>{v}</span>
                </div>
              ))}
            </div>
          </div>
          <div>
            <div className="flex items-center justify-between mb-2">
              <Label>Memory budget</Label>
              <span className="mono text-[11px]" style={{ color: "var(--ink-mut)" }}>{card ? `${card.toFixed(1)} GiB VRAM` : "—"}</span>
            </div>
            {rest === null ? <div className="text-[12px]" style={{ color: "var(--ink-mut)" }}>The engine has not reported it.</div> : (
              <>
                <div className="h-[8px] w-full rounded-[4px] overflow-hidden flex" style={{ background: "var(--bg-hover)" }}>
                  <div style={{ width: `${(100 * weights!) / card}%`, background: "var(--accent)" }} />
                  <div style={{ width: `${(100 * cache!) / card}%`, background: "var(--ok)" }} />
                  <div style={{ width: `${(100 * rest) / card}%`, background: "var(--warn)" }} />
                </div>
                <div className="flex items-center justify-between gap-2 flex-wrap mt-2 mono text-[10.5px]" style={{ color: "var(--ink-mut)" }}>
                  {([["var(--accent)", "Model", weights!], ["var(--ok)", "Token cache", cache!], ["var(--warn)", "Buffers & free", rest]] as const).map(([color, name, v]) => (
                    <span key={name} className="inline-flex items-center gap-1"><span className="dot" style={{ width: 6, height: 6, background: color }} />{name} {v.toFixed(1)}</span>
                  ))}
                </div>
                <div className="text-[11px] mt-1.5" style={{ color: "var(--ink-mut)" }}>As the engine reported when it last started.</div>
              </>
            )}
          </div>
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
