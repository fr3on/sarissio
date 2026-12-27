import { useEffect, useState } from "react"
import { zone } from "./prefs"
import { remote, type Sample } from "./studio"

/** What the server's database recorded. */
export type Past = {
  samples: Sample[]
  requests: Recorded[]
  events: { t: number; what: string; outcome: string | null }[]
  total: number
  failed: number
  /** Watt-hours of the last day. */
  energy_wh?: number
  /** Totals of the last 30 days. */
  month?: { requests: number; failed: number; read: number; written: number; cached: number } | null
}
export type Recorded = { t: number; path: string; ok: boolean; first: number | null; total: number; messages: number | null; context: number | null; thoughts: number | null; repeats: number | null; id: string | null; tools: number | null; cached: number | null; output: number | null; reasoning: number | null; speed: number | null; finish: string | null; agent: string | null; who: string | null }

export const RANGES = [[60, "1h"], [1440, "24h"], [10080, "7d"], [0, "All"]] as [number, string][]

export async function readPast(minutes: number) {
  const reply = await remote<Past>("history", { minutes })
  // The database counts in seconds, the page in milliseconds.
  return reply.error ? reply : { ...reply, samples: reply.samples.map((s) => ({ ...s, at: s.at * 1000 })) }
}

/** Ask when shown and when the range changes, then every half minute. `null` asks nothing. */
export function usePast(minutes: number | null, every = 30_000) {
  const [past, setPast] = useState<(Past & { error?: string }) | null>(null)
  useEffect(() => {
    setPast(null)
    if (minutes === null) return
    let timer: number
    let stopped = false
    const load = async () => {
      const reply = await readPast(minutes)
      if (stopped) return
      setPast(reply)
      timer = window.setTimeout(load, every)
    }
    load()
    return () => {
      stopped = true
      clearTimeout(timer)
    }
  }, [minutes, every])
  return past
}

export const when = (seconds: number) =>
  new Date(seconds * 1000).toLocaleString([], { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false, timeZone: zone() })

const sum = (list: (number | null)[]) => list.reduce<number>((a, b) => a + (b ?? 0), 0)

/** Totals over the requests shown; only those the engine reported are counted. */
export function totals(list: Recorded[]) {
  const seen = list.filter((r) => r.output !== null)
  const read = sum(seen.map((r) => r.context))
  const firsts = seen.flatMap((r) => (r.first === null ? [] : [r.first])).sort((a, b) => a - b)
  const speeds = seen.flatMap((r) => (r.speed && (r.output ?? 0) >= 16 ? [r.speed] : []))
  return {
    read,
    written: sum(seen.map((r) => r.output)),
    cached: read ? sum(seen.map((r) => r.cached)) / read : null,
    first: firsts.length ? firsts[Math.floor(firsts.length / 2)] : null,
    speed: speeds.length ? sum(speeds) / speeds.length : null,
  }
}

/** Share of the prompt that did not have to be read again. */
export const reused = (r: Recorded) => (r.cached === null || !r.context ? "—" : `${Math.round((100 * r.cached) / r.context)}%`)
