/** Read the two services' journals: each request's start and done lines become one item. */

export type Source = "engine" | "gateway" | "events"
export type Level = "INFO" | "WARN" | "ERR"
export type Line = { key: string; at: number; ts: string; src: Source; lvl: Level; msg: string }

export type Request = {
  id: string
  short: string
  model: string | null
  messages: number | null
  tools: number | null
  prompt: number | null
  max: number | null
  cached: number | null
  output: number | null
  reasoning: number | null
  ttft: number | null
  speed: number | null
  took: number | null
  finish: string | null
  done: boolean
}
/** One row: a request with the lines about it, or a single other line. */
export type Item = { key: string; at: number; lvl: Level; lines: Line[]; req: Request | null }
export type Flag = { bad: boolean; text: string }

/** "Dec 22 15:59:09" in milliseconds. The journal names no year: a date ahead of now is last year's. */
export function moment(ts: string, now = Date.now()) {
  const parse = (year: number) => Date.parse(ts.replace(/ (\d\d:)/, ` ${year} $1`))
  const year = new Date(now).getFullYear()
  const at = parse(year)
  return (at > now + 86_400_000 ? parse(year - 1) : at) || 0
}

export function parseLine(src: "engine" | "gateway", text: string): Omit<Line, "key"> {
  const m = text.match(/^(\w{3} +\d+ [\d:]+) \S+ [^:]+: (.*)$/)
  const raw = m?.[2] ?? text
  const msg = raw.replace(/^[IWE] /, "")
  // A request line is judged by how it ended, not by words that happen to be in it.
  const words = msg.startsWith("req ") ? (msg.match(/finish=\S+/)?.[0] ?? "") : msg
  // The gateway reports a request it could not serve as "POST /v1/...: why".
  const unserved = src === "gateway" && /^[A-Z]+ \/\S*: /.test(msg)
  // An agent that hangs up or presses stop is reported the same way, and is not a failure.
  const left = unserved && /Broken pipe|Connection reset|Connection aborted/.test(msg)
  const lvl = left ? "WARN" : raw.startsWith("E ") || unserved || /failed|error|panic/i.test(words) ? "ERR" : raw.startsWith("W ") || /warn/i.test(words) ? "WARN" : "INFO"
  const ts = m?.[1] ?? ""
  return { at: moment(ts), ts, src, lvl, msg }
}

/** Lines that are alike get different keys, which stay the same between readings. */
export function keyed(lines: Omit<Line, "key">[]): Line[] {
  const seen = new Map<string, number>()
  return lines.map((l) => {
    const base = `${l.src} ${l.ts} ${l.msg}`
    const nth = seen.get(base) ?? 0
    seen.set(base, nth + 1)
    return { ...l, key: `${base} #${nth}` }
  })
}

const number = (msg: string, pattern: RegExp) => {
  const found = msg.match(pattern)?.[1]
  return found === undefined ? null : Number(found)
}

/** `lines` in time order. A start line may have left the journal window, and an end may never come. */
export function group(lines: Line[]): Item[] {
  const items: Item[] = []
  const requests = new Map<string, Item>()
  for (const line of lines) {
    const head = line.src === "engine" ? line.msg.match(/^req (\S+) (\S+)/) : null
    const done = head?.[2] === "done"
    if (!head || !(done || / (msgs|prompt)=\d/.test(line.msg))) {
      items.push({ key: line.key, at: line.at, lvl: line.lvl, lines: [line], req: null })
      continue
    }
    const id = head[1]
    let item = requests.get(id)
    if (!item) {
      const short = id.replace(/^[a-z]+[-_]/i, "").slice(0, 6)
      const req: Request = { id, short, model: null, messages: null, tools: null, prompt: null, max: null, cached: null, output: null, reasoning: null, ttft: null, speed: null, took: null, finish: null, done: false }
      item = { key: `req ${id}`, at: line.at, lvl: line.lvl, lines: [], req }
      requests.set(id, item)
      items.push(item)
    }
    item.lines.push(line)
    if (line.lvl === "ERR" || (line.lvl === "WARN" && item.lvl === "INFO")) item.lvl = line.lvl
    const r = item.req!
    // Everything read here is near the start of a line; a very long one is not searched to its end.
    const msg = line.msg.slice(0, 2000)
    r.prompt = number(msg, / prompt=(\d+)/) ?? r.prompt
    if (done) {
      r.done = true
      r.finish = msg.match(/ finish=(\S+)/)?.[1] ?? null
      r.cached = number(msg, /\(cache (\d+)\)/)
      r.output = number(msg, / gen=(\d+)/)
      r.reasoning = number(msg, / reason=(\d+)/)
      r.ttft = number(msg, / ttft=([\d.]+)s/)
      r.speed = number(msg, / ([\d.]+) tok\/s/)
      r.took = number(msg, / ([\d.]+)s$/)
    } else {
      r.model = msg.match(/ model=(\S+)/)?.[1] ?? null
      r.messages = number(msg, / msgs=(\d+)/)
      r.tools = number(msg, / tools=(\d+)/)
      r.max = number(msg, / max_tokens=(\d+)/)
    }
  }
  return items
}

/** A request with no end after this long is not still being answered. */
const LOST = 15 * 60_000
export const running = (item: Item, now = Date.now()) => !item.req?.done && now - item.at < LOST

/** Where the requests view can start. Each service sends its last `most` lines, so one that is cut
 *  off says nothing before its first: earlier than that, the other's lines would stand alone. */
export function windowStart(services: { at: number }[][], most = 1000) {
  const starts = services.map((lines) => ({ full: lines.length >= most, at: Math.min(...lines.map((l) => l.at).filter(Boolean)) })).filter((s) => Number.isFinite(s.at))
  const cut = starts.filter((s) => s.full).map((s) => s.at)
  return cut.length ? Math.max(...cut) : starts.length ? Math.min(...starts.map((s) => s.at)) : 0
}

export const cacheShare = (r: Request) => (r.cached === null || !r.prompt ? null : Math.round((100 * r.cached) / r.prompt))

export function flags(r: Request | null): Flag[] {
  if (!r?.done) return []
  const found: Flag[] = []
  // A test call that asks for one token ends by length on purpose.
  if (r.finish === "length" && (r.max ?? r.output ?? 0) > 16) {
    found.push({ bad: true, text: r.output && (r.reasoning ?? 0) >= r.output ? "no answer" : "cut at limit" })
  }
  const share = cacheShare(r)
  if (share !== null && share < 25 && (r.prompt ?? 0) > 4000 && (r.messages ?? 0) > 2) found.push({ bad: false, text: "low cache" })
  if ((r.ttft ?? 0) > 5) found.push({ bad: false, text: "slow start" })
  return found
}
