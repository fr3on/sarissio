import { useEffect, useState } from "react"

export type Theme = "light" | "dark" | "system"

/** The chosen theme, kept in this browser, and whether it comes out dark. */
export function useTheme() {
  const [theme, setTheme] = useState<Theme>(() => (localStorage.getItem("theme") as Theme) || "system")
  const [dark, setDark] = useState(false)

  useEffect(() => {
    const query = matchMedia("(prefers-color-scheme: dark)")
    const set = () => {
      const on = theme === "dark" || (theme === "system" && query.matches)
      setDark(on)
      document.documentElement.dataset.theme = on ? "dark" : "light"
    }
    localStorage.setItem("theme", theme)
    set()
    query.addEventListener("change", set)
    return () => query.removeEventListener("change", set)
  }, [theme])

  return { theme, setTheme, dark }
}
