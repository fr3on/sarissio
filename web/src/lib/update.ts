export type State = { app?: string; version: string; engine: string | null; channel: "git" | "release"; running: boolean; last: "ok" | "failed" | null; seconds?: number | null; lastBuild?: number | null; log: string[]; error?: string }

export const minutes = (seconds: number) => seconds < 90 ? "about a minute" : `about ${Math.round(seconds / 60)} min`

/** Where the build stands, from the last `[done/total]` line, and what is left at this server's pace. */
export function progress(state: State) {
  const found = [...state.log.join("\n").matchAll(/^\[(\d+)\/(\d+)\]/gm)].pop()
  if (!found) return null
  const done = Number(found[1]), total = Number(found[2])
  const left = done < total && state.seconds && done > 20 ? `${minutes(state.seconds * (total - done) / done)} left` : ""
  return { done, total, left }
}
