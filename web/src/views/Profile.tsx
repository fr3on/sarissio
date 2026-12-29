import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from "react"
import { call, type Session } from "@/lib/api"
import { navigate } from "@/lib/router"
import { count, k } from "@/lib/format"
import { usePast } from "@/lib/past"
import { pref, zone, ZONES } from "@/lib/prefs"
import { scheme } from "@/lib/scheme"
import { remote, type Status } from "@/lib/studio"
import type { Ui } from "@/App"
import { ProfileNav } from "@/views/ProfileNav"
import { Usage } from "@/views/Usage"

type Device = { id: string; agent: string; from: string; since: number; seen: number; current: boolean }
type Me = { username: string; display: string; email: string; devices: Device[] }
type Key = { name: string; tail: string; scope: "full" | "inference" }
type Keys = { entries?: Key[]; used?: { name: string; t: number }[]; required?: boolean; key?: string }

const ago = (seconds: number) => {
  const s = Math.max(0, Date.now() / 1000 - seconds)
  return s < 60 ? "now" : s < 3600 ? `${Math.round(s / 60)}m ago` : s < 86_400 ? `${Math.round(s / 3600)}h ago` : `${Math.round(s / 86_400)}d ago`
}

/** "Chrome · macOS" from what a browser says about itself. */
function device(agent: string) {
  const browser = ["Edg", "OPR", "Firefox", "Chrome", "Safari"].find((n) => agent.includes(`${n}/`))
  const system = [["iPhone", "iPhone"], ["iPad", "iPad"], ["Android", "Android"], ["Mac OS", "macOS"], ["Windows", "Windows"], ["Linux", "Linux"]].find(([n]) => agent.includes(n))
  const name = browser === "Edg" ? "Edge" : browser === "OPR" ? "Opera" : browser
  return [system?.[1], name ?? (agent.split("/")[0] || "Unknown program")].filter(Boolean).join(" · ")
}

function Row({ title, help, children }: { title: string; help: string; children: ReactNode }) {
  return (
    <div className="pref-row">
      <div>
        <div className="pr-t">{title}</div>
        <div className="pr-d">{help}</div>
      </div>
      {children}
    </div>
  )
}

function Block({ id, title, help, children }: { id: string; title: string; help: string; children: ReactNode }) {
  return (
    <section className="block" id={id}>
      <div>
        <h2 className="b-title">{title}</h2>
        <p className="b-desc">{help}</p>
      </div>
      <div className="b-body">{children}</div>
    </section>
  )
}

export function Profile({ status, ui, session, dark, setDark, signOut, usage }: { usage: boolean; status: Status; ui: Ui; session: Session; dark: boolean; setDark: (dark: boolean) => void; signOut: () => void }) {
  const [me, setMe] = useState<Me | null>(null)
  const [keys, setKeys] = useState<Keys>({})
  const [keyError, setKeyError] = useState("")
  const [form, setForm] = useState({ display: "", email: "" })
  const [tz, setTz] = useState(zone() ?? "")
  const [passwords, setPasswords] = useState({ current: "", new: "" })
  const [passwordError, setPasswordError] = useState("")
  const [adding, setAdding] = useState<{ name: string; scope: string; secret?: string; error?: string } | null>(null)
  const [, redraw] = useState(0)
  const [section, setSection] = useState(location.hash.slice(1) || "account")
  const past = usePast(1440)
  const url = `${scheme(status)}://${status.address}/v1`

  const profile = useCallback(async (args: object) => {
    const reply = await call<Me>("profile", args)
    if (!reply.error) setMe(reply)
    return reply
  }, [])
  const readKeys = useCallback(async () => {
    const reply = await remote<Keys>("keys", { do: "list" })
    setKeyError(reply.error ?? "")
    if (!reply.error) setKeys(reply)
  }, [])

  useEffect(() => {
    profile({ do: "get" }).then((r) => !r.error && setForm({ display: r.display, email: r.email }))
    readKeys()
  }, [profile, readKeys])
  useEffect(() => {
    if (usage || !location.hash) return
    setSection(location.hash.slice(1))
    const timer = setTimeout(() => document.getElementById(location.hash.slice(1))?.scrollIntoView(), 200)
    return () => clearTimeout(timer)
  }, [usage])

  const name = me?.display || me?.username || session.account || ""
  const month = past?.month
  const entries = keys.entries ?? []
  const lastUsed = new Map((keys.used ?? []).map((u) => [u.name, u.t]))
  const devices = me?.devices ?? []

  async function save(e: FormEvent) {
    e.preventDefault()
    const reply = await profile({ do: "save", ...form })
    pref.set("tz", tz)
    ui.toast(reply.error ?? "Profile saved")
  }

  async function changePassword(e: FormEvent) {
    e.preventDefault()
    const reply = await profile({ do: "password", ...passwords })
    setPasswordError(reply.error ?? "")
    if (reply.error) return
    setPasswords({ current: "", new: "" })
    ui.toast("Password updated. Other browsers were signed out.")
  }

  async function addKey() {
    if (!adding) return
    const reply = await remote<Keys>("keys", { do: "add", name: adding.name.trim(), scope: adding.scope })
    if (reply.error || !reply.key) return setAdding({ ...adding, error: reply.error ?? "No key was made." })
    setKeys(reply)
    setAdding({ ...adding, secret: reply.key, error: undefined })
  }

  const revoke = (key: string) =>
    ui.confirm({
      title: `Revoke "${key}"?`,
      text: "Whatever uses this key stops working at once.",
      yes: "Revoke",
      run: async () => {
        const reply = await remote<Keys>("keys", { do: "remove", name: key })
        if (reply.error) return ui.toast(reply.error)
        setKeys(reply)
        ui.toast("API key revoked")
      },
    })

  const copyMain = async () => {
    const reply = await remote<{ key: string }>("key")
    if (reply.error) return ui.toast(reply.error)
    ui.copy(reply.key, "Copied API key")
  }

  const toggle = (id: string, label: string) => {
    const on = pref.get(id, "on") === "on"
    return <button className="switch" role="switch" aria-checked={on} aria-label={label} onClick={() => (pref.set(id, on ? "off" : "on"), redraw((n) => n + 1))} />
  }
  const range = pref.get("charts", "1440")

  return (
    <div className="v2 profile">
      <div className="inner narrow">
        <div className="prof-head">
          <div className="ph-l">
            <div className="avatar-lg">{name.charAt(0).toUpperCase()}</div>
            <div style={{ minWidth: 0 }}>
              <div className="ph-title"><h1>{name}</h1><span className="role-pill">Owner</span></div>
              <div className="ph-sub">
                <span>{me?.email || me?.username}</span><span>·</span><span>{status.address}</span><span>·</span><span>Sarissio {status.versions.gateway}</span>
              </div>
            </div>
          </div>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button className="btn" type="button" disabled={!keys.required} onClick={() => setAdding({ name: "", scope: "inference" })}>+ New API key</button>
            <button className="btn btn-danger" type="button" onClick={signOut}>Sign out</button>
          </div>
        </div>

        <ProfileNav at={usage ? "usage" : section} go={(id) => (setSection(id), usage ? navigate(`/profile#${id}`) : document.getElementById(id)?.scrollIntoView({ behavior: "smooth" }))} />

        {usage ? (
          <Usage />
        ) : (
          <>

            <div className="kpis">
              <div><div className="kpi-k">Requests (30d)</div><div className="kpi-v">{month ? count(month.requests) : "—"}</div><div className="kpi-s">{month?.requests ? `${((100 * (month.requests - month.failed)) / month.requests).toFixed(1)}% succeeded` : "none yet"}</div></div>
              <div><div className="kpi-k">Tokens processed</div><div className="kpi-v">{month ? k(month.read + month.written) : "—"}</div><div className="kpi-s">{month?.read ? `${Math.round((100 * month.cached) / month.read)}% prefix cached` : "—"}</div></div>
              <div><div className="kpi-k">API keys</div><div className="kpi-v">{keys.required ? entries.length + 1 : 0}</div><div className="kpi-s">{keys.required ? "the main key and named ones" : "no key is asked for"}</div></div>
              <div><div className="kpi-k">Active sessions</div><div className="kpi-v">{devices.length || "—"}</div><div className="kpi-s">browsers signed in</div></div>
            </div>

            <Block id="account" title="Account" help="Who is signed in to this console.">
              <form style={{ display: "flex", flexDirection: "column", gap: 16 }} onSubmit={save}>
                <div className="field-grid">
                  <div className="field"><label htmlFor="f-name">Display name</label><input id="f-name" className="input" maxLength={64} value={form.display} placeholder={me?.username} onChange={(e) => setForm({ ...form, display: e.target.value })} /></div>
                  <div className="field"><label htmlFor="f-email">Email / handle</label><input id="f-email" className="input mono" maxLength={128} value={form.email} onChange={(e) => setForm({ ...form, email: e.target.value })} /></div>
                </div>
                <div className="field-grid">
                  <div className="field"><label htmlFor="f-tz">Time zone</label><select id="f-tz" className="select" value={tz} onChange={(e) => setTz(e.target.value)}>{ZONES.map((z) => <option key={z} value={z}>{z || "Local browser (auto)"}</option>)}</select></div>
                  <div className="field"><label htmlFor="f-host">Default endpoint</label><input id="f-host" className="input mono" readOnly value={url} style={{ color: "var(--ink-3)", background: "var(--bg-side)" }} /></div>
                </div>
                <div className="form-foot"><span className="hint">Kept on your own server. You sign in as {me?.username}.</span><button className="btn btn-primary" type="submit">Save changes</button></div>
              </form>
            </Block>

            <Block id="keys" title="API keys" help="One for each agent, person or device that calls the OpenAI and Anthropic compatible addresses.">
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                <span className="hint">{keys.required === false ? <>No key is asked for now. Turn on “Require API key” in <a className="u-link" href="/settings/network">Settings</a>.</> : "A new key is shown only once."}</span>
                <button className="btn btn-sm" type="button" disabled={!keys.required} onClick={() => setAdding({ name: "", scope: "inference" })}>+ New key</button>
              </div>
              {keyError && <div className="hint" style={{ color: "var(--red)" }}>{keyError}</div>}
              <div className="table-wrap">
                <table className="keys">
                  <thead><tr><th>Name</th><th>Scope</th><th>Last used</th><th>Actions</th></tr></thead>
                  <tbody>
                    {keys.required && (
                      <tr>
                        <td><div className="key-name">Main key</div><div className="key-tok">kept on the server</div></td>
                        <td><span className="scope-tag">full</span></td>
                        <td className="mono" style={{ fontSize: 11.5 }}>—</td>
                        <td><button className="link-btn" type="button" onClick={copyMain}>Copy</button></td>
                      </tr>
                    )}
                    {keys.entries && !entries.length && <tr><td colSpan={4}><div className="no-data">{keys.required ? "No named keys yet. Make one for each agent or device." : "No keys yet."}</div></td></tr>}
                    {entries.map((key) => (
                      <tr key={key.name}>
                        <td><div className="key-name">{key.name}</div><div className="key-tok">sr-••••{key.tail}</div></td>
                        <td><span className="scope-tag">{key.scope}</span></td>
                        <td className="mono" style={{ fontSize: 11.5 }}>{lastUsed.has(key.name) ? ago(lastUsed.get(key.name)!) : "not yet"}</td>
                        <td><button className="link-btn danger" type="button" onClick={() => revoke(key.name)}>Revoke</button></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </Block>

            <Block id="security" title="Security" help="Your sign-in password and the browsers signed in now.">
              <form style={{ display: "flex", flexDirection: "column", gap: 14, paddingBottom: 18, borderBottom: "1px solid var(--line)" }} onSubmit={changePassword}>
                <div className="field-grid">
                  <div className="field"><label htmlFor="p-cur">Current password</label><input id="p-cur" className="input" type="password" autoComplete="current-password" required value={passwords.current} onChange={(e) => setPasswords({ ...passwords, current: e.target.value })} /></div>
                  <div className="field"><label htmlFor="p-new">New password</label><input id="p-new" className="input" type="password" autoComplete="new-password" placeholder="At least 10 characters" minLength={10} required value={passwords.new} onChange={(e) => setPasswords({ ...passwords, new: e.target.value })} /></div>
                </div>
                <div className="form-foot"><span className="hint" style={{ color: passwordError ? "var(--red)" : undefined }}>{passwordError || "Changing it signs out every other browser."}</span><button className="btn" type="submit">Update password</button></div>
              </form>
              <div>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 8, gap: 10, flexWrap: "wrap" }}>
                  <span style={{ fontSize: 12.5, fontWeight: 600, color: "var(--ink)" }}>Active sessions</span>
                  {devices.length > 1 && <button className="link-btn danger" style={{ margin: 0 }} type="button" onClick={() => profile({ do: "others" })}>Sign out other sessions</button>}
                </div>
                {!devices.length && <div className="no-data">{me ? "No signed-in browsers to show." : "Loading…"}</div>}
                {devices.map((d) => (
                  <div className="sess-row" key={d.id}>
                    <div>
                      <div className="sr-t">{device(d.agent)}{d.current && <span className="cur-pill">This device</span>}</div>
                      <div className="sr-m">{d.from} · {ago(d.seen)}</div>
                    </div>
                    {!d.current && <button className="btn btn-sm" type="button" onClick={() => profile({ do: "revoke", id: d.id })}>Sign out</button>}
                  </div>
                ))}
              </div>
            </Block>

            <Block id="preferences" title="Preferences" help="Appearance, the default Overview range and quiet notices. Kept in this browser.">
              <Row title="Appearance" help="Used on every page in this browser.">
                <div className="seg" role="group" aria-label="Theme">
                  <button type="button" className={dark ? "" : "active"} onClick={() => setDark(false)}>Light</button>
                  <button type="button" className={dark ? "active" : ""} onClick={() => setDark(true)}>Dark</button>
                </div>
              </Row>
              <Row title="Default Overview range" help="The time window selected when you open Overview.">
                <div className="seg" role="group" aria-label="Default range">
                  {[["5", "Live"], ["60", "1h"], ["1440", "24h"], ["10080", "7d"]].map(([value, label]) => (
                    <button key={value} type="button" className={range === value ? "active" : ""} onClick={() => (pref.set("charts", value), redraw((n) => n + 1))}>{label}</button>
                  ))}
                </div>
              </Row>
              <Row title="Failed request alerts" help="Show a red count beside Requests when some of the latest ones failed.">{toggle("alert-failed", "Failed request alerts")}</Row>
              <Row title="Flagged command alerts" help="Show a mark beside Overview when the decision model flags a command.">{toggle("alert-flagged", "Flagged command alerts")}</Row>
            </Block>

            <section className="block" style={{ paddingBottom: 0 }}>
              <div><h2 className="b-title">Session</h2><p className="b-desc">Leave this console.</p></div>
              <div className="b-body" style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: 12 }}>
                <span className="hint">Signed in as {me?.username ?? session.account}.</span>
                <button className="btn btn-danger" type="button" onClick={signOut}>Sign out</button>
              </div>
            </section>
          </>
        )}
      </div>

      {adding && (
        <div className="modal-dim open" onClick={(e) => e.target === e.currentTarget && setAdding(null)}>
          <div className="modal" role="dialog" aria-modal="true" aria-labelledby="km-title">
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <h3 id="km-title">Create API key</h3>
              <button className="btn btn-icon btn-ghost" type="button" aria-label="Close" onClick={() => setAdding(null)}>✕</button>
            </div>
            {adding.secret ? (
              <>
                <div className="hint">Copy this key now — it won't be shown again.</div>
                <div className="key-reveal"><span>{adding.secret}</span><button className="btn btn-sm" type="button" onClick={() => ui.copy(adding.secret!, "Copied API key")}>Copy</button></div>
                <div style={{ display: "flex", justifyContent: "flex-end" }}><button className="btn btn-primary" type="button" onClick={() => setAdding(null)}>Done</button></div>
              </>
            ) : (
              <form style={{ display: "flex", flexDirection: "column", gap: 12 }} onSubmit={(e) => (e.preventDefault(), addKey())}>
                <div className="field"><label htmlFor="nk-name">Label</label><input id="nk-name" className="input" autoFocus required maxLength={32} placeholder="e.g. Claude Code laptop" value={adding.name} onChange={(e) => setAdding({ ...adding, name: e.target.value, error: undefined })} /></div>
                <div className="field"><label htmlFor="nk-scope">Scope</label><select id="nk-scope" className="select" value={adding.scope} onChange={(e) => setAdding({ ...adding, scope: e.target.value })}><option value="inference">inference (model requests only)</option><option value="full">full (also the gateway's status and metrics)</option></select></div>
                {adding.error && <div className="hint" style={{ color: "var(--red)" }}>{adding.error}</div>}
                <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}><button className="btn" type="button" onClick={() => setAdding(null)}>Cancel</button><button className="btn btn-primary" type="submit">Create key</button></div>
              </form>
            )}
          </div>
        </div>
      )}
    </div>
  )
}
