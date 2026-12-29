import { navigate } from "@/lib/router"

const SECTIONS = [["account", "Account"], ["usage", "Usage"], ["keys", "API keys"], ["security", "Security"], ["preferences", "Preferences"]]

/** The pills over the profile: Usage is a page of its own, the others are parts of one page. */
export function ProfileNav({ at, go }: { at: string; go: (id: string) => void }) {
  return (
    <nav className="sec-nav" aria-label="Profile sections">
      {SECTIONS.map(([id, label]) => (
        <button key={id} type="button" className={at === id ? "active" : ""} aria-current={at === id ? "page" : undefined} onClick={() => (id === "usage" ? navigate("/profile/usage") : go(id))}>{label}</button>
      ))}
    </nav>
  )
}
