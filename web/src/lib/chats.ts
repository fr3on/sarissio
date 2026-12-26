import { useCallback, useEffect, useState } from "react"
import { call, folderName } from "./api"

export type Kind = "u" | "a" | "t" | "c" | "e"
export type Mark = [Kind, number, string]
export type Chat = {
  source: string
  project: string
  title: string
  id: string
  records: number
  errors: number
  subagents: number
  date: string
  dna: Mark[]
}

export const KINDS: [Kind, string, string][] = [
  ["u", "prompt", "var(--dna-user)"],
  ["a", "reply", "var(--dna-asst)"],
  ["t", "tool", "var(--dna-tool)"],
  ["c", "read", "var(--dna-ctx)"],
  ["e", "error", "var(--dna-err)"],
]
/** The chat a record belongs to: its own id, or one on its timeline. */
export const chatOf = (chats: Chat[], id: string) => chats.find((c) => c.id === id || c.dna.some((m) => m[2] === id))
export const colorOf = (source: string) => (source === "opencode" ? "var(--accent)" : "var(--warn)")
export const nameOf = (c: Chat) => c.title || "Untitled chat"
/** Quick chats started without a folder of their own are one group. */
export const GENERAL = "General"
export const projectOf = (c: Chat) => {
  const name = folderName(c.project)
  return /^scratch-\d{4}-\d\d-\d\d/.test(name) || name === "Default Project" ? GENERAL : name
}

/** `watch`: a page that shows the chats is open, so keep asking: the sync program adds more. */
export function useChats(watch: boolean) {
  const [chats, setChats] = useState<Chat[]>([])
  const [error, setError] = useState("")
  const load = useCallback(async () => {
    const r = await call<{ chats: Chat[] }>("map")
    setError(r.error ?? "")
    if (!r.error) setChats(r.chats.toSorted((a, b) => b.date.localeCompare(a.date)))
  }, [])
  useEffect(() => {
    load()
    if (!watch) return
    const timer = setInterval(load, 15_000)
    return () => clearInterval(timer)
  }, [load, watch])
  return { chats, error, reload: load }
}
