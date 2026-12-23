import { useEffect, useState } from "react"
import { remote } from "@/lib/studio"

// One request per account, however many cards show it.
const asked = new Map<string, Promise<string>>()

const fetched = (org: string) => {
  let logo = asked.get(org)
  if (!logo) asked.set(org, (logo = remote<{ src: string }>("hub", { do: "logo", org }).then((r) => {
    if (r.error) asked.delete(org) // asked again the next time the page is opened
    return r.error ? "" : r.src
  })))
  return logo
}

/** The picture of the account the base model comes from; its first letter until then, or without one. */
export function BaseLogo({ base, name, size = "size-[52px]" }: { base: string; name: string; size?: string }) {
  const org = base.includes("/") ? base.split("/")[0] : ""
  const [src, setSrc] = useState("")
  useEffect(() => {
    let wanted = true
    setSrc("")
    if (org) void fetched(org).then((s) => wanted && setSrc(s))
    return () => { wanted = false }
  }, [org])
  const box = `${size} rounded-[10px] b-all shrink-0`
  return src ? <img className={`${box} object-cover`} src={src} alt="" />
    : <span className={`${box} grid place-items-center text-[18px] font-semibold uppercase`} style={{ background: "var(--bg-hover)", color: "var(--ink-mut)" }} aria-hidden="true">{(org || name).charAt(0)}</span>
}
