let token = document.querySelector<HTMLMetaElement>('meta[name="token"]')?.content ?? ""

/** The app makes a new page token each time it starts: a tab that was open asks for the new one. */
async function newToken() {
  const page = new DOMParser().parseFromString(await (await fetch("/", { cache: "no-store" })).text(), "text/html")
  const fresh = page.querySelector<HTMLMetaElement>('meta[name="token"]')?.content
  if (!fresh || fresh === token) return false
  token = fresh
  return true
}

export async function call<T>(path: string, body: unknown = {}): Promise<T & { error?: string }> {
  const send = () => fetch(`/api/${path}`, { method: "POST", headers: { "X-Token": token }, body: JSON.stringify(body) })
  try {
    let reply = await send()
    // Refused before anything was done, so asking again is safe.
    if (reply.status === 403 && (await newToken())) reply = await send()
    if (reply.status === 403) return { error: "Reload the page." } as T & { error: string }
    if (reply.status === 401) {
      dispatchEvent(new Event("signed-out"))
      return { error: "Sign in again." } as T & { error: string }
    }
    return await reply.json()
  } catch {
    return { error: "The app is not running." } as T & { error: string }
  }
}

export type Row = { id: string; date: string; who: string; text: string }
export type Transcript = { title: string; rows: Row[] }
export type Hit = Row & { title: string; folder: string }
export type Chat = {
  source: string
  project: string
  title: string
  id: string
  records: number
  errors: number
  subagents: number
  date: string
}

export const folderName = (path: string) => path.split("/").pop() || path
export const sourceOf = (id: string) => (id.startsWith("cc:") ? "Claude Code" : "opencode")

export type Session = { server: boolean; has_account: boolean; signed_in: boolean; account: string | null; set_up: boolean; ssh: string; downloads: string[]; code_file: string | null }

/** `navigator.clipboard` exists only on this computer or over HTTPS. */
export function copyText(text: string): Promise<void> {
  const byHand = () => {
    const box = document.body.appendChild(document.createElement("textarea"))
    box.value = text
    box.select()
    const done = document.execCommand("copy")
    box.remove()
    return done ? Promise.resolve() : Promise.reject(new Error("copy refused"))
  }
  // Plain http pages have no clipboard object, and some browsers refuse it: copy the old way then.
  return navigator.clipboard ? navigator.clipboard.writeText(text).catch(byHand) : byHand()
}
