export const k = (n: number) => (n < 1000 ? String(n) : `${Math.round(n / 1000)}k`)
export const gb = (n: number) => (n / 2 ** 30).toFixed(1)
export const secs = (s: number | null, digits = 1) => (typeof s === "number" ? `${s.toFixed(digits)}s` : "—")
export const clock = (ago: number) => new Date(Date.now() - ago * 1000).toLocaleTimeString("en-GB")
