import { useSyncExternalStore } from "react"

/** The address bar is the state: every page has its own, so back, reload and bookmarks work. */
const listeners = new Set<() => void>()
const changed = () => listeners.forEach((f) => f())
addEventListener("popstate", changed)

export function navigate(path: string) {
  if (path !== location.pathname) history.pushState(null, "", path)
  changed()
}

export const to = (page: string, arg = "", sub = "") => (page === "overview" ? "/" : `/${page}${[arg, sub].map((p) => p && `/${encodeURIComponent(p)}`).join("")}`)

function decode(part: string) {
  try {
    return decodeURIComponent(part)
  } catch {
    return part // a mistyped address: use it as it is
  }
}

export function useRoute() {
  const path = useSyncExternalStore(
    (f) => (listeners.add(f), () => void listeners.delete(f)),
    () => location.pathname,
  )
  const [page = "", arg = "", sub = ""] = path.slice(1).split("/")
  return { page: page || "overview", arg: decode(arg), sub: decode(sub) }
}

// Plain links to the app's own pages change the page without loading it again.
addEventListener("click", (e) => {
  const link = (e.target as Element).closest?.("a[href^='/']")
  if (!link || link.hasAttribute("download") || e.defaultPrevented || e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return
  e.preventDefault()
  navigate(link.getAttribute("href")!)
})
