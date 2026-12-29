import { Eye, Plus } from "lucide-react"
import { useState, type ReactNode } from "react"
import { BaseLogo } from "@/components/BaseLogo"
import { Room } from "@/components/Room"
import { SlotFace } from "@/components/SlotFace"
import { useCard } from "@/lib/card"
import { projectOf, type Chat } from "@/lib/chats"
import { clock, feed } from "@/lib/feed"
import { count, gb, k, secs } from "@/lib/format"
import { RANGES, reused, totals, usePast, when } from "@/lib/past"
import { pref, zone } from "@/lib/prefs"
import { to } from "@/lib/router"
import { scheme } from "@/lib/scheme"
import type { Card, Sample, Status } from "@/lib/studio"
import type { Ui } from "@/App"

const ago = (seconds: number) => {
  const s = Math.max(0, Math.round(Date.now() / 1000 - seconds))
  return s < 60 ? "just now" : s < 5400 ? `${Math.round(s / 60)} min ago` : s < 172_800 ? `${Math.round(s / 3600)} h ago` : `${Math.round(s / 86_400)} days ago`
}

// "muse-glimmer-1.5-30b-w4a8.rad" reads as "Muse Glimmer 1.5 30B": the packing is left out.
const friendly = (file: string) =>
  file
    .replace(/\.rad$/, "")
    .replace(/-(i?q\d+r?|w\d+a\d+)(-.*)?$/, "") // q4, iq4r-v4, w4a8 and what follows
    .split("-")
    .map((word) => (/^[a-z]?\d+[a-z]$/.test(word) ? word.toUpperCase() : word.charAt(0).toUpperCase() + word.slice(1)))
    .join(" ")

const short = (name: string) => name.split("/").pop() || name

const METRICS = [
  { id: "speed", label: "Writing speed", color: "var(--accent)", unit: " tok/s" },
  { id: "read", label: "Reading speed", color: "var(--warn)", unit: " tok/s" },
  { id: "context", label: "Context", color: "var(--ink)", unit: "" },
  { id: "busy", label: "GPU busy", color: "var(--ok)", unit: "%" },
] as const

type ChartProps = { samples: Sample[]; span: number; pick: (s: Sample) => number | null; color: string; format: (v: number) => string; height: number; top?: number; onHover: (s: Sample | null) => void }

/** A filled line over time. A stretch with nothing recorded is left empty, not drawn across. */
function Chart({ samples, span, pick, color, format, height, top, onHover }: ChartProps) {
  const [at, setAt] = useState<Sample | null>(null)
  const held = samples.filter((s) => pick(s) != null)
  const now = samples.at(-1)?.at ?? Date.now()
  const since = now - (samples[0]?.at ?? now)
  const width = (span ? Math.min(span, Math.max(since, 300_000)) : since) || 1
  const max = top ?? Math.max(10, ...held.map((s) => pick(s)!)) * 1.15
  const W = 760, left = 44, right = 8, upper = 8, lower = 18
  const x = (s: Sample) => left + (W - left - right) * (1 - (now - s.at) / width)
  const y = (v: number) => upper + (height - upper - lower) * (1 - Math.min(max, v) / max)
  const gap = Math.max(150_000, (width / 300) * 3)
  const lines: Sample[][] = []
  held.forEach((s, i) => (i && s.at - held[i - 1].at <= gap ? lines.at(-1)!.push(s) : lines.push([s])))
  const points = (line: Sample[]) => line.map((s) => `${x(s).toFixed(1)},${y(pick(s)!).toFixed(1)}`).join(" ")
  const time = (ms: number) => new Date(ms).toLocaleString([], { ...(width > 86_400_000 ? { month: "short", day: "numeric" } : {}), hour: "2-digit", minute: "2-digit", hour12: false, timeZone: zone() })
  const base = height - lower
  const hover = (s: Sample | null) => (setAt(s), onHover(s))

  return (
    <svg viewBox={`0 0 ${W} ${height}`} style={{ width: "100%", height: "auto", display: "block" }} role="img" aria-label="Chart over time"
      onPointerMove={(e) => {
        const box = e.currentTarget.getBoundingClientRect()
        const want = (W * (e.clientX - box.left)) / box.width
        hover(held.reduce<Sample | null>((best, s) => (!best || Math.abs(x(s) - want) < Math.abs(x(best) - want) ? s : best), null))
      }}
      onPointerLeave={() => hover(null)}>
      {[0, 0.5, 1].map((f) => <line key={f} x1={left} x2={W - right} y1={y(max * f)} y2={y(max * f)} stroke={f ? "var(--line)" : "var(--line-strong)"} />)}
      {[0, 1].map((f) => <text key={f} x={left - 8} y={y(max * f) + 3} textAnchor="end" fill="var(--ink-mut)" className="mono" fontSize="9.5">{f ? format(max).replace(" tok/s", "") : "0"}</text>)}
      {lines.map((line, i) => line.length > 1 && <polygon key={i} points={`${x(line[0])},${base} ${points(line)} ${x(line.at(-1)!)},${base}`} fill={color} fillOpacity="0.09" />)}
      {lines.map((line, i) => <polyline key={i} points={points(line.length > 1 ? line : [line[0], line[0]])} fill="none" stroke={color} strokeWidth={line.length > 1 ? 1.9 : 4} strokeLinejoin="round" strokeLinecap="round" />)}
      {at && <line x1={x(at)} x2={x(at)} y1={upper} y2={base} stroke="var(--ink)" strokeDasharray="2 2" opacity="0.5" />}
      {[0, 0.5, 1].map((f) => <text key={f} x={left + f * (W - left - right)} y={height - 4} textAnchor={f === 0 ? "start" : f === 1 ? "end" : "middle"} fill="var(--ink-mut)" className="mono" fontSize="9.5">{f === 1 ? "now" : time(now - width * (1 - f))}</text>)}
    </svg>
  )
}

/** One of the loaded models: what it does, what it holds, and what it is doing now. */
function Mixed({ primary, mark, name, role, state, busy, meta, href = "/models", off }: { primary?: boolean; mark: ReactNode; name: string; role: string; state: string; busy: boolean; meta: ReactNode; href?: string; off?: boolean }) {
  return (
    <a className={`mix-item ${primary ? "is-primary" : ""}`} href={href}>
      <div className="mi-top">
        <div className="mi-l">
          {mark}
          <div style={{ minWidth: 0 }}>
            <div className="mi-name" title={name}>{name}</div>
            <div className="mi-role">{role}</div>
          </div>
        </div>
        <span className={`status-pill ${off ? "sp-off" : busy ? "sp-blue" : "sp-ok"}`}>{!busy && !off && <span className="mi-dot" />}{state}</span>
      </div>
      <div className="mi-meta">{meta}</div>
    </a>
  )
}

function Head({ title, href, link, children }: { title: string; href?: string; link?: string; children?: ReactNode }) {
  return (
    <div className="sec-head">
      <h2 className="sec-title">{title}</h2>
      {children}
      {href && <a className="u-link" href={href}>{link}</a>}
    </div>
  )
}

/** Where a part of the page has nothing to show yet: it says so, and what would fill it. */
const Nothing = ({ children, tall }: { children: ReactNode; tall?: boolean }) => <div className={`no-data ${tall ? "tall" : ""}`}>{children}</div>

const Line = ({ name, children }: { name: string; children: ReactNode }) => <div className="kv"><span>{name}</span><span>{children}</span></div>

/** The fan's speed in words, then the number. */
const fanText = (rpm: number) => (rpm <= 0 ? "fan stopped" : `${rpm < 2000 ? "quiet" : rpm < 3500 ? "moderate" : rpm < 4800 ? "loud" : "very loud"} · ${Math.round(rpm)} rpm`)

function GpuCard({ card, index, name, role, busy }: { card: Card; index: number; name: string; role: string; busy: boolean }) {
  const load = card.busy ?? 0
  const used = card.used ?? 0
  const bar = (percent: number, color: string) => <div className="gs-bar"><i style={{ width: `${Math.min(100, percent)}%`, background: color }} /></div>
  return (
    <div className="gpu-card">
      <div className="gpu-head">
        <span className="gl-l">
          <span className={`live-dot ${busy ? "pulse" : ""}`} style={{ background: busy ? "var(--accent)" : "var(--ok)" }} />
          <span className="gl-idx">GPU {index}</span>
          <span className="gl-name">{name}</span>
          <span className="gl-tag">{card.vendor === "amd" ? "AMD · ROCm" : "NVIDIA · CUDA"}</span>
        </span>
        <span className="gl-role">{role}</span>
      </div>
      <div className="gpu-stats">
        <div><div className="gs-k">Load</div><div className="gs-v">{card.busy == null ? "—" : `${load}%`}</div>{bar(load, busy ? "var(--accent)" : "var(--ok)")}</div>
        <div><div className="gs-k">Temp</div><div className="gs-v">{card.temp == null ? "—" : `${Math.round(card.temp)}°C`}</div>{bar(((card.temp ?? 0) / 95) * 100, "var(--line-strong)")}</div>
        <div><div className="gs-k">Power</div><div className="gs-v">{card.watts == null ? "—" : <>{Math.round(card.watts)} <small>W</small></>}</div>{bar((card.watts ?? 0) / 3.5, "var(--line-strong)")}</div>
        <div title="It can look full: the engine reserves its memory."><div className="gs-k">VRAM</div><div className="gs-v">{gb(used)} <small>/ {gb(card.total)} GB</small></div>{bar((100 * used) / (card.total || 1), "var(--ink)")}</div>
      </div>
    </div>
  )
}

export function Overview({ status, samples, ui, chats }: { status: Status; samples: Sample[]; ui: Ui; chats: Chat[] }) {
  const gpuCard = useCard()
  const { engine, gateway, settings } = status
  const active = gateway?.active ?? []
  const live = !!active.length
  // More requests than slots: the engine holds the rest in line. Those writing are surely in a slot,
  // and of those reading the ones that have run longest.
  const inSlot = new Set([...active].sort((a, b) => Number(b.writing) - Number(a.writing) || b.seconds - a.seconds).slice(0, settings.seqs))
  const served = active.filter((r) => inSlot.has(r))
  const waiting = active.filter((r) => !inSlot.has(r))
  const small = settings.seqs > 32
  const used = engine?.kv_tokens_used ?? 0
  const total = engine?.kv_tokens_total || 1
  const running = active.reduce((sum, r) => sum + r.context, 0)
  const scale = running > used && running ? used / running : 1
  const url = `${scheme(status)}://${status.address}/v1`
  const writer = status.models.find((m) => m.file === settings.model)
  const mixed = status.models.find((m) => m.file === settings.second)
  const writerName = friendly(settings.model)
  const mixedName = mixed ? short(mixed.base) || friendly(mixed.file) : ""
  const held = (name: string) => (engine?.vram?.[name] ? `${(engine.vram[name] / 2 ** 30).toFixed(1)} GB` : "")
  const decisions = gateway?.decisions
  const since = decisions?.ago
  const decided = !decisions?.total ? "nothing asked yet" : `${count(decisions.total)} decided${since == null ? "" : ` · ${since < 60 ? `${since}s` : `${Math.round(since / 60)} min`} ago`}`

  const [range, choose] = useState(() => Number(pref.get("charts", "1440")))
  const setRange = (minutes: number) => (pref.set("charts", String(minutes)), choose(minutes))
  const past = usePast(range === 5 ? null : range)
  const charts = range === 5 ? samples : (past?.samples ?? [])
  const span = range * 60_000
  const [metric, setMetric] = useState<(typeof METRICS)[number]["id"]>("speed")
  const [hovered, setHovered] = useState<Sample | null>(null)
  const [powered, setPowered] = useState<Sample | null>(null)
  // Power has its own range, so looking back at it leaves the chart above alone.
  const [powerRange, setPowerRange] = useState(range)
  const powerPast = usePast(powerRange === 5 ? null : powerRange)
  const powerCharts = powerRange === 5 ? samples : (powerPast?.samples ?? [])
  const finished = usePast(0, 10_000) // from the database, so it survives restarts
  const [filter, setFilter] = useState("all")
  const [shown, setShown] = useState("all") // which live tiles stand out
  const [sizing, setSizing] = useState(false)
  // Only two models on a card leave anything to choose.
  const sizable = !!mixed && !!engine && settings.split !== "each"

  // The cards, or the one an older server reports.
  const cards: Card[] = status.gpus?.length ? status.gpus : status.gpu ? [{ vendor: status.nvidia_only ? "nvidia" : "amd", name: null, ...status.gpu }] : []
  const sum = (pick: (c: Card) => number | null) => cards.reduce((all, c) => all + (pick(c) ?? 0), 0)
  const vram = sum((c) => c.used)
  const room = sum((c) => c.total)
  const watts = sum((c) => c.watts)
  const temp = Math.max(0, ...cards.map((c) => c.temp ?? 0))
  // The fastest fan of those reported; a card with none says nothing, a stopped fan says 0.
  const fans = cards.flatMap((c) => (c.fan == null ? [] : [c.fan]))
  const cardName = (c: Card, i: number) => c.name?.replace(/^NVIDIA /, "") ?? (i === 0 ? gpuCard.short : c.vendor === "amd" ? "AMD card" : "NVIDIA card")

  const recent = finished?.requests ?? []
  const firsts = recent.flatMap((r) => (r.first === null ? [] : [r.first])).sort((a, b) => a - b)
  const median = firsts.length ? firsts[Math.floor(firsts.length / 2)] : null
  const failed = recent.filter((r) => !r.ok)
  const reasons = [...failed.reduce((all, r) => all.set(r.finish ?? "no answer", (all.get(r.finish ?? "no answer") ?? 0) + 1), new Map<string, number>())].sort((a, b) => b[1] - a[1])
  const average = recent.length ? recent.reduce((all, r) => all + r.total, 0) / recent.length : null
  const sums = totals(recent)
  const hit = Number.isFinite(engine?.prefix_hit_rate) ? Math.round(100 * engine!.prefix_hit_rate) : null
  const rows = recent.filter((r) => filter === "all" || r.finish === filter).slice(0, 12)

  const agents = [...active.reduce((all, r) => all.set(r.agent ?? "Other", (all.get(r.agent ?? "Other") ?? 0) + 1), new Map<string, number>())].sort((a, b) => b[1] - a[1])
  const projects = [...chats.reduce((all, c) => all.set(projectOf(c), (all.get(projectOf(c)) ?? 0) + 1), new Map<string, number>())].sort((a, b) => b[1] - a[1])
  const bars = (list: [string, number][], link?: (name: string) => string) =>
    list.map(([name, n]) => {
      const inside = <><span className="tp-name">{name}</span><span className="tp-bar-wrap"><span className="tp-bar"><i style={{ width: `${(100 * n) / list[0][1]}%` }} /></span>{count(n)}</span></>
      return link ? <a key={name} className="top-proj-row" href={link(name)}>{inside}</a> : <div key={name} className="top-proj-row">{inside}</div>
    })

  const chosen = METRICS.find((m) => m.id === metric)!
  const value = (s: Sample): number | null => (metric === "context" ? (s.context == null ? null : (s.context * total) / 100) : s[metric])
  const format = (v: number) => (metric === "context" ? k(Math.round(v)) : `${v >= 1000 ? count(Math.round(v)) : Number(v.toFixed(1))}${chosen.unit}`)
  // Speeds of nothing running are left out of the average, so it says how fast work went.
  const values = charts.flatMap((s) => {
    const v = value(s)
    return v == null || (!v && metric !== "context" && metric !== "busy") ? [] : [v]
  })
  const pointed = hovered ? value(hovered) : null
  const big = pointed ?? (values.length ? values.reduce((a, b) => a + b, 0) / values.length : null)
  const rangeName = range === 5 ? "last 5 minutes" : (RANGES.find(([m]) => m === range)?.[1] ?? "")
  const drawn = powerCharts.filter((s) => s.watts != null)
  const power = powered?.watts ?? watts
  const kwh = finished?.energy_wh == null ? null : finished.energy_wh / 1000

  // Reading images is something the writing model does, not a model of its own.
  const loaded = engine ? 1 + (mixed ? 1 : 0) : 0
  // A decision model that could join, when the mix has none.
  const spare = !mixed && !status.sglang ? status.models.filter((m) => m.task === "decision").sort((a, b) => b.bytes - a.bytes)[0] : undefined
  const tiles = 1 + (mixed || spare ? 1 : 0) + (writer?.vision ? 1 : 0)

  return (
    <div className="v2 ov">
      <div className="inner">
        <div className="hero-bar">
          <div className="hero-kicker">
            <span className={`live-dot ${live ? "pulse" : ""}`} style={{ background: live ? "var(--accent)" : undefined }} />
            <span>Active mix · <b>{loaded} {loaded === 1 ? "model" : "models"}</b>{cards.length > 0 && ` · ${[...new Set(cards.map((c) => (c.vendor === "amd" ? "ROCm" : "CUDA")))].join(" + ")}`}</span>
          </div>
          <div className="endpoint-strip">
            <span className="live-dot" style={{ background: ui.tone }} />
            <span className="ep-url">{url}</span>
            <button className="btn btn-sm" type="button" onClick={() => ui.copy(url, "Copied endpoint URL")}>Copy</button>
            <button className="btn btn-ghost btn-sm" type="button" onClick={() => ui.settings("network")}>Setup</button>
          </div>
        </div>

        {!engine && (
          <div className="ghost">
            <div className="ghost-head"><i className="ghost-bar" style={{ width: 130, height: 10 }} /><span>No model loaded. The models at work show up here.</span></div>
            <div className="ghost-cols">
              {[["Speed", "70%"], ["Context", "55%"], ["Requests", "40%"]].map(([name, width]) => <div key={name}>{name}<i className="ghost-bar" style={{ width }} /></div>)}
            </div>
          </div>
        )}
        {engine && (
          <div className="mix-strip" aria-label="Active model mix" style={{ gridTemplateColumns: tiles === 1 ? "1fr" : tiles === 2 ? "1.48fr 1fr" : undefined }}>
            <Mixed primary mark={<BaseLogo base={writer?.base ?? ""} name={writerName} size="size-[34px]" />} href={to("models", settings.model)} name={writerName} role="Writes" busy={live} state={live ? "Working" : "Ready"} meta={<><span>{held("qwen4") || (writer ? `${gb(writer.bytes)} GB file` : "")}</span><span>·</span><span>{active.length} of {settings.seqs} busy</span></>} />
            {spare && <Mixed off mark={<div className="model-mark"><Plus size={14} /></div>} href={to("models", spare.file)} name="Decision model" role="Not in the mix" busy={false} state="Off" meta={<span>Add {short(spare.base) || friendly(spare.file)} to check commands and prune repeats</span>} />}
            {mixed && <Mixed mark={<BaseLogo base={mixed.base} name={mixedName} size="size-[30px]" />} href={to("models", mixed.file)} name={mixedName} role="Decides" busy={!!decisions?.running} state={decisions?.running ? "Deciding" : "Ready"} meta={<><span>{held("d1")}</span><span>·</span><span>{decided}</span></>} />}
            {writer?.vision && <Mixed mark={<div className="model-mark"><Eye size={14} /></div>} href={to("models", settings.model)} name="Vision" role="Reads images" busy={false} state="Ready" meta={<span>Part of the model</span>} />}
          </div>
        )}

        <div className="vitals">
          <div>
            <div className="v-k"><span>Context pool</span><span className="mono">{engine ? `${Math.round((100 * used) / total)}%` : "—"}</span></div>
            <div className="v-num" title={engine ? `Room for ${(total / settings.context).toFixed(1)} chats of ${k(settings.context)}. A heavier model leaves less.` : undefined}>{engine ? k(used) : "—"}<small>/ {engine ? k(total) : "—"}</small></div>
            <div className="v-bar ctx-slices" role="group" aria-label="Context memory by request">
              {active.map((r, i) => (
                <button key={i} type="button" className="ctx-slice" title={`Request ${i + 1} · about ${k(r.context)} (${r.writing ? "writing" : "reading"})`} onClick={() => ui.inspect(`Request ${i + 1}`, r)}
                  style={{ width: `${(100 * r.context * scale) / total}%`, background: r.writing ? "var(--accent)" : "var(--warn)" }} />
              ))}
              <div className="ctx-slice" title="Kept for later: cached chats" style={{ width: `${(100 * Math.max(0, used - running * scale)) / total}%`, background: "var(--line-strong)", border: 0 }} />
            </div>
            <div className="v-sub">
              <span className="v-legend">
                {[["var(--accent)", "writing"], ["var(--warn)", "reading"], ["var(--line-strong)", "cached"]].map(([color, name]) => <span key={name} className="v-leg-i"><i style={{ background: color }} />{name}</span>)}
                {sizable && <button type="button" className="link-btn" style={{ margin: 0 }} aria-expanded={sizing} onClick={() => setSizing(!sizing)}>{sizing ? "Close" : "Change size"}</button>}
              </span>
            </div>
          </div>
          <div>
            <div className="v-k"><span>Total VRAM</span><span className="mono">{cards.length} {cards.length === 1 ? "GPU" : "GPUs"}</span></div>
            <div className="v-num">{room ? gb(vram) : "—"}<small>/ {room ? gb(room) : "—"} GB</small></div>
            <div className="v-bar"><div className="v-seg" style={{ width: `${(100 * vram) / (room || 1)}%`, background: "var(--ink)" }} /></div>
            <div className="v-sub">{cards.map(cardName).join(" + ") || "no card"}</div>
          </div>
          <div>
            <div className="v-k"><span>Power &amp; temp</span></div>
            <div className="v-num">{cards.length ? `${Math.round(watts)} W` : "—"}<small>{temp ? `· ${Math.round(temp)}°C` : ""}</small></div>
            <div className="v-bar"><div className="v-seg" style={{ width: `${Math.min(100, watts / (cards.length * 3.5 || 1))}%`, background: live ? "var(--accent)" : "var(--ok)" }} /></div>
            <div className="v-sub">{[live && `busy ${cards.map((c) => `${c.busy ?? 0}%`).join(" / ")}`, fans.length ? fanText(Math.max(...fans)) : !live && "quiet"].filter(Boolean).join(" · ")}</div>
          </div>
          <div>
            <div className="v-k"><span>Recent TTFT</span><span className="mono">{recent.length} req</span></div>
            <div className="v-num">{median === null ? "—" : `${median.toFixed(2)} s`}<small>median</small></div>
            <div className="v-bar"><div className="v-seg" style={{ width: `${hit ?? 0}%`, background: "var(--ok)" }} /></div>
            <div className="v-sub">{hit === null ? "—" : `${hit}% cache hit`}{firsts.length ? ` · max ${firsts.at(-1)!.toFixed(2)} s` : ""}</div>
          </div>
        </div>
        {sizable && sizing && <Room status={status} ui={ui} close={() => setSizing(false)} />}

        {!cards.length && <Nothing>No graphics card was reported.</Nothing>}
        {cards.length > 0 && (
          <div className="gpu-lines" >
            {cards.map((c, i) => <GpuCard key={i} card={c} index={i} name={cardName(c, i)} busy={live} role={cards.length === 1 ? [writerName, mixedName].filter(Boolean).join(" · ") : ""} />)}
            {cards.length === 1 && (
              <div className="gpu-card empty">
                <div className="gpu-head"><span className="gl-l"><span className="live-dot" style={{ background: "var(--line-strong)" }} /><span className="gl-idx">GPU 1</span><span className="gl-name">Empty slot</span></span></div>
                <div className="ghost ghost-row" title="A second card shows up here once one is installed."><span>VRAM</span><i className="ghost-bar" /><span>No card</span></div>
              </div>
            )}
          </div>
        )}

        <div className="main-grid">
          <div>
            <div className="chart-block">
              <div className="chart-top">
                <div className="metric-tabs" role="tablist">
                  {METRICS.map((m) => <button key={m.id} type="button" role="tab" aria-selected={metric === m.id} className={`metric-tab ${metric === m.id ? "active" : ""}`} onClick={() => setMetric(m.id)}>{m.label}</button>)}
                </div>
                <div className="range-pills" role="group" aria-label="Timeframe">
                  {[[5, "Live"] as [number, string], ...RANGES].map(([minutes, label]) => <button key={label} type="button" className={range === minutes ? "active" : ""} onClick={() => setRange(minutes)}>{label}</button>)}
                </div>
              </div>
              <div className="chart-stat-row">
                <div className="chart-big">{big === null ? "—" : format(big)}<span>{hovered ? when(hovered.at / 1000) : `average · ${rangeName}`}</span></div>
                <span className="sec-meta">{values.length ? `Peak ${format(Math.max(...values))}` : ""}</span>
              </div>
              {values.length ? <Chart samples={charts} span={span} pick={value} color={chosen.color} format={format} height={160} top={metric === "busy" ? 100 : metric === "context" ? total : undefined} onHover={setHovered} /> : <Nothing tall>{past?.error ?? `No ${chosen.label.toLowerCase()} was recorded in this time. It fills in while the model works.`}</Nothing>}
            </div>

            <div className="slots-section">
              <Head title="Live requests">
                <span className="sec-meta">{!ui.blocked && !live && `Waiting for requests${recent[0] ? ` · last one ${ago(recent[0].t)}` : ""} · `}{served.length} of {settings.seqs} slots busy{waiting.length ? ` · ${waiting.length} waiting` : ""}</span>
                <div className="slot-filter" role="group" aria-label="Filter live requests" style={{ marginLeft: "auto" }}>
                  {["all", "writing", "reading", "idle"].map((f) => <button key={f} type="button" className={shown === f ? "active" : ""} onClick={() => setShown(f)}>{f[0].toUpperCase() + f.slice(1)}</button>)}
                </div>
              </Head>
              {ui.blocked ? <div className="blocked-box">{ui.blocked}</div> : (
                <div className={`slots-strip ${small ? "small" : ""}`}>
                  {/* One tile for every slot; the busy ones are filled, in the order they are listed. */}
                  {Array.from({ length: settings.seqs }, (_, i) => {
                    const r = served[i]
                    const number = String(i + 1).padStart(2, "0")
                    const what = !r ? "idle" : r.writing ? "writing" : "reading"
                    return (
                      <button key={i} type="button" disabled={!r} className={`slot-btn ${what} ${shown === "all" || shown === what ? "" : "dim"}`} onClick={() => r && ui.inspect(`Request ${i + 1}`, r)}
                        title={r ? `Slot ${number}: ${what} for ${r.seconds}s · about ${k(r.context)} · ${r.messages} msg${r.removed ? ` · ${r.removed} removed` : ""}` : `Slot ${number}: asleep`}>
                        <span className="slot-l">
                          <span className="slot-ico"><SlotFace awake={!!r} /></span>
                          <span className="slot-meta"><span className="slot-num">{number}</span><span className="slot-tok">{r ? `~${k(r.context)}` : "z"}</span></span>
                        </span>
                        {r && <span className="eq" aria-hidden><i /><i /><i /></span>}
                      </button>
                    )
                  })}
                </div>
              )}
              {!ui.blocked && waiting.length > 0 && (
                <div className="slot-line">
                  <SlotFace awake={false} />
                  <span>{waiting.length} more waiting for a slot · longest wait {Math.round(Math.max(...waiting.map((r) => r.seconds)))}s</span>
                </div>
              )}
            </div>

            <div className="power-section">
              <Head title="Power draw">
                <span className="sec-meta">{cards.length > 1 ? "Main card" : "The card"}</span>
                <div className="range-pills" role="group" aria-label="Power timeframe" style={{ marginLeft: "auto" }}>
                  {[[5, "Live"] as [number, string], ...RANGES].map(([minutes, label]) => <button key={label} type="button" className={powerRange === minutes ? "active" : ""} onClick={() => setPowerRange(minutes)}>{label}</button>)}
                </div>
              </Head>
              <div className="power-box">
                <div className="power-stats">
                  <div><div className="pw-k">{powered ? when(powered.at / 1000) : "Live power"}</div><div className="pw-v">{cards.length ? Math.round(power) : "—"}<small>W</small></div></div>
                  <div><div className="pw-k">Average</div><div className="pw-v">{drawn.length ? Math.round(drawn.reduce((all, s) => all + s.watts!, 0) / drawn.length) : "—"}<small>W</small></div></div>
                  <div><div className="pw-k">Peak</div><div className="pw-v">{drawn.length ? Math.round(Math.max(...drawn.map((s) => s.watts!))) : "—"}<small>W</small></div></div>
                  <div><div className="pw-k">Energy, last 24 h</div><div className="pw-v">{kwh === null ? "—" : kwh.toFixed(1)}<small>kWh</small></div></div>
                  {cards.length > 1 && <div><div className="pw-k">Split</div><div className="pw-v">{cards.map((c) => `${Math.round(c.watts ?? 0)} W`).join(" / ")}</div></div>}
                </div>
                {drawn.length ? <Chart samples={powerCharts} span={powerRange * 60_000} pick={(s) => s.watts ?? null} color="var(--ink)" format={(v) => `${Math.round(v)}W`} height={120} onHover={setPowered} /> : <Nothing>No power readings in this time.</Nothing>}
              </div>
            </div>

            <div className="req-section">
              <div className="sec-head">
                <div style={{ display: "flex", alignItems: "center", gap: 12, flexWrap: "wrap" }}>
                  <h2 className="sec-title">Recent finished</h2>
                  <div className="filter-pills">
                    {["all", "tool_calls", "stop"].map((f) => <button key={f} type="button" className={`fp ${filter === f ? "active" : ""}`} onClick={() => setFilter(f)}>{f === "all" ? "All" : f}</button>)}
                  </div>
                </div>
                <a className="u-link" href="/requests/finished">{finished && !finished.error ? `View all ${count(finished.total)}` : "View all"}</a>
              </div>
              {!rows.length ? <Nothing>{!finished ? "Loading…" : (finished.error ?? (recent.length ? `None of the latest ended with ${filter}.` : "Finished requests show up here."))}</Nothing> : (
                <div className="table-scroll">
                  <table className="req">
                    <thead><tr><th>Time</th><th className="r">Context</th><th className="r">Cached</th><th className="r col-hide-sm">Output</th><th className="r">tok/s</th><th className="r col-hide-sm">TTFT</th><th className="r col-hide-sm">Total</th><th className="r">Ended</th></tr></thead>
                    <tbody>
                      {rows.map((r, i) => (
                        <tr key={i} style={{ cursor: "pointer" }} onClick={() => ui.inspect("Finished request", r)}>
                          <td className="time" title={when(r.t)}>{new Date(r.t * 1000).toDateString() === new Date().toDateString() ? clock(r.t) : when(r.t).replace(/:\d\d$/, "")}</td>
                          <td className="r">{r.context === null ? "—" : k(r.context)}</td>
                          <td className="r"><span className="cache-cell">{r.cached !== null && !!r.context && <span className="mini-bar"><i style={{ width: `${(100 * r.cached) / r.context}%` }} /></span>}<span style={{ color: "var(--ok)" }}>{reused(r)}</span></span></td>
                          <td className="r col-hide-sm">{r.output === null ? "—" : k(r.output)}</td>
                          <td className="r strong">{r.speed === null ? "—" : r.speed.toFixed(1)}</td>
                          <td className="r col-hide-sm">{secs(r.first, 2)}</td>
                          <td className="r col-hide-sm">{secs(r.total)}</td>
                          <td className="r"><span className="end-tag" style={{ color: r.ok ? undefined : "var(--red)" }}>{r.finish === "tool_calls" ? "tools" : (r.finish ?? (r.ok ? "ok" : "error"))}</span></td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          </div>

          <aside className="rail">
            <div className="rail-sec">
              <Head title="Cache & latency" href="/requests/finished" link="History" />
              {!recent.length ? <Nothing>Nothing finished yet.</Nothing> : <>
              {recent.length > 0 && <div className="health-bar"><div style={{ width: `${(100 * (recent.length - failed.length)) / recent.length}%`, background: "var(--ok)" }} /><div style={{ width: `${(100 * failed.length) / recent.length}%`, background: "var(--red)" }} /></div>}
              <Line name={`Last ${recent.length} requests`}>{recent.length - failed.length} ok · <span style={{ color: failed.length ? "var(--red)" : undefined }}>{failed.length} failed</span></Line>
              <Line name="Avg prefix cache hit"><span style={{ color: "var(--ok)" }}>{hit === null ? "—" : `${hit}%`}</span></Line>
              <Line name="Median / max TTFT">{median === null ? "—" : `${median.toFixed(2)}s / ${firsts.at(-1)!.toFixed(2)}s`}</Line>
              <Line name="Avg total time">{average === null ? "—" : `${average.toFixed(1)}s`}</Line>
              {reasons.length > 0 && <div className="fail-break" aria-label="Failure breakdown">{reasons.slice(0, 4).map(([why, n]) => <div className="fb-row" key={why}><span>{why}</span><b>{n}</b></div>)}</div>}
              </>}
            </div>

            <div className="rail-sec">
              <Head title="Connected agents"><span className="sec-meta">{active.length} active</span></Head>
              {agents.length ? bars(agents) : (
                <div className="ghost">
                  {[["52%", "60%"], ["38%", "35%"], ["45%", "20%"]].map(([name, bar]) => <div key={name} className="ghost-line"><i className="ghost-bar" style={{ width: name }} /><i className="ghost-bar" style={{ width: bar }} /></div>)}
                  <div className="ghost-note">No agent is asking right now</div>
                </div>
              )}
            </div>

            <div className="rail-sec">
              <Head title="Context & pool savings" href="/pool" link="Shared Pool" />
              <Line name={`Read from cache, last ${recent.length}`}>{sums.cached === null ? "—" : `${k(Math.round(sums.cached * sums.read))} tok`}</Line>
              <Line name="Repeats pruned now">{count(active.reduce((all, r) => all + (r.removed ?? 0), 0))}</Line>
              <Line name="Written">{k(sums.written)} tok</Line>
              <Line name="Energy, last 24 h">{kwh === null ? "—" : `${kwh.toFixed(1)} kWh`}</Line>
            </div>

            <div className="rail-sec">
              <Head title="Activity" href="/logs" link="Logs" />
              {!feed(status, finished && !finished.error ? finished : null).length && <Nothing>Nothing has happened yet.</Nothing>}
              {feed(status, finished && !finished.error ? finished : null).map((item, i) => (
                <div className="act-row" key={i} title={`${when(item.t)} · ${item.title}`}>
                  <span className="act-ts">{clock(item.t)}</span>
                  <span className="act-msg" style={{ color: item.flagged ? "var(--warn)" : undefined }}>{item.text}</span>
                  {item.score !== undefined && <span className={`act-cnt ${item.flagged ? "warn" : "ok"}`}>{item.score}</span>}
                </div>
              ))}
            </div>

            <div className="rail-sec">
              <Head title="Most active projects" href="/projects" link={projects.length ? `All ${projects.length}` : "Projects"} />
              {projects.length ? bars(projects.slice(0, 5), (name) => to("project", name)) : <Nothing>No projects yet. Saved and synced chats show up here.</Nothing>}
            </div>

            <div className="rail-sec">
              <Head title="Runtime config" href="/settings" link="Settings" />
              <Line name="Engine">{engine?.version ? `${status.sglang ? "SGLang" : "Radiance"} ${engine.version}` : "—"}</Line>
              <Line name="Gateway">Sarissio {status.versions.gateway}</Line>
              <Line name="Driver">{status.driver ?? "—"}</Line>
              <Line name="Pool / max request">{engine ? k(total) : "—"} / {k(settings.context)}</Line>
              {!status.sglang && <Line name="Guess-ahead">{settings.guess ? `On · draft ${settings.guess}` : "Off"}</Line>}
              <Line name="Uptime">{engine ? (engine.uptime_s > 86_400 ? `${Math.floor(engine.uptime_s / 86_400)}d ${Math.floor((engine.uptime_s % 86_400) / 3600)}h` : `${Math.floor(engine.uptime_s / 3600)}h ${Math.floor((engine.uptime_s % 3600) / 60)}m`) : "—"}</Line>
            </div>
          </aside>
        </div>
      </div>
    </div>
  )
}
