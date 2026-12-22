import { useEffect, useState } from "react"
import type { Job } from "@/components/Jobs"
import { call } from "@/lib/api"
import type { Settings as Values } from "@/lib/studio"

export type Banner = { bad: boolean; text: string } | null

/** Settings changes waiting for, or having, their turn on the server. */
export function useJobs(reload: () => void, setBanner: (banner: Banner) => void) {
  const [jobs, setJobs] = useState<Job[]>([])

  /** Queue a change: it is applied on its own while the app stays usable. */
  async function submit(changes: Partial<Values>, force = false, rehearse = false, done?: () => void) {
    const r = await call<{ jobs: Job[] }>("apply", { settings: changes, force, rehearse })
    if (r.error) return setBanner({ bad: true, text: r.error })
    setBanner(null)
    setJobs(r.jobs)
    done?.()
  }

  const pending = jobs.some((j) => j.state === "queued" || j.state === "running")
  useEffect(() => {
    let last = ""
    const load = async () => {
      const r = await call<{ jobs: Job[] }>("jobs")
      if (r.error) return
      setJobs(r.jobs)
      // What the server says changes when one ends.
      const ended = r.jobs.filter((j) => j.state !== "queued" && j.state !== "running").map((j) => j.id).join()
      if (last && ended !== last) reload()
      last = ended || " "
    }
    load()
    const timer = setInterval(load, pending ? 1500 : 10_000)
    return () => clearInterval(timer)
  }, [pending, reload])

  return { jobs, submit }
}
