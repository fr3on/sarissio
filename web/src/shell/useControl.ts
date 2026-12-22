import { useCallback } from "react"
import type { Ask } from "@/components/Confirm"
import { remote, type Status } from "@/lib/studio"
import type { Banner } from "@/shell/useJobs"

/** Start, stop and restart; anything that cuts requests off is asked about first. */
export function useControl(status: Status | null, reload: () => void, setAsk: (ask: Ask) => void, setBanner: (banner: Banner) => void) {
  const control = useCallback(async (verb: "start" | "stop" | "restart", force = false) => {
    setBanner(null)
    for (const service of verb === "stop" ? ["engine"] : ["engine", "gateway"]) {
      if (service === "gateway" && status?.services.gateway.state === "active") continue
      const r = await remote<{ busy?: number }>("control", { service, verb, force })
      if (r.error) return setBanner({ bad: true, text: r.error })
      if (r.busy)
        return setAsk({ title: `${r.busy} request(s) are running`, text: "Going on cuts them off.", yes: verb === "stop" ? "Stop anyway" : "Restart anyway", run: () => control(verb, true) })
    }
    reload()
  }, [status, reload])

  const confirm = (verb: "stop" | "restart") =>
    setAsk({ title: verb === "stop" ? "Stop the engine?" : "Restart the engine?", text: verb === "stop" ? "Agents cannot use the model until you start it again." : "Agents wait about a minute.", yes: verb === "stop" ? "Stop" : "Restart", run: () => control(verb) })

  return { control, confirm }
}
