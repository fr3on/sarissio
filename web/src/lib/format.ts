// 1723888 is "1.7M", 1048576 is "1M", 262144 is "262k".
export const k = (n: number) => (n < 1000 ? String(n) : n < 999_500 ? `${Math.round(n / 1000)}k` : `${Number((n / 1e6).toFixed(1))}M`)
export const gb = (n: number) => (n / 2 ** 30).toFixed(1)
export const secs = (s: number | null, digits = 1) => (typeof s === "number" ? `${s.toFixed(digits)}s` : "—")
export const clock = (ago: number) => new Date(Date.now() - ago * 1000).toLocaleTimeString("en-GB")
/** A whole number with its thousands marked: 13,288. */
export const count = (n: number) => n.toLocaleString("en-US")
