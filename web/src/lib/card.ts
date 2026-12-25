import { useEffect, useState } from "react"
import { remote } from "@/lib/studio"

// The card does not change while the page is open, so it is asked once.
let asked: Promise<string> | null = null

/** The graphics card's name as the server reports it, and its last word for tight places. */
export function useCard() {
  const [name, setName] = useState("")
  useEffect(() => {
    let wanted = true
    asked ??= remote<{ card: string }>("hardware").then((r) => {
      if (r.error) asked = null
      return r.error ? "" : (r.card ?? "")
    })
    void asked.then((n) => wanted && setName(n))
    return () => { wanted = false }
  }, [])
  return { name: name || "Graphics card", short: name.split(" ").pop() || "GPU" }
}
