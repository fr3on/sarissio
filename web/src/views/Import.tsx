import { useCallback, useEffect, useState } from "react"
import { count } from "@/lib/format"
import { Table, num, td } from "@/components/bits"
import { call } from "@/lib/api"

type Project = { name: string; chats: number; bytes: number; records: number }
type Job = { running: boolean; done: number; total: number; added: number; error: string }

const size = (n: number) => (n > 1e9 ? `${(n / 1e9).toFixed(1)} GB` : n > 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.ceil(n / 1e3)} KB`)
const short = (name: string) => name.replace(/^-Users-[^-]+-/, "")

export function Import({ onChange }: { onChange: () => void }) {
  const [projects, setProjects] = useState<Project[]>([])
  const [picked, setPicked] = useState<Set<string>>(new Set())
  const [job, setJob] = useState<Job | null>(null)
  const [note, setNote] = useState("")
  const [sure, setSure] = useState("")

  const load = useCallback(async () => {
    const r = await call<{ projects: Project[]; job: Job }>("projects")
    if (r.error) return setNote(r.error)
    setProjects(r.projects.toSorted((a, b) => b.bytes - a.bytes))
    if (r.job.running) setJob(r.job)
    onChange()
  }, [onChange])
  useEffect(() => void load(), [load])

  useEffect(() => {
    if (!job?.running) return
    const timer = setTimeout(async () => {
      const next = await call<Job>("progress")
      setJob(next)
      setNote(next.running ? `Reading file ${count(next.done)} of ${count(next.total)}…` : next.error || `Done: ${count(next.added)} records added.`)
      if (!next.running) load()
    }, 700)
    return () => clearTimeout(timer)
  }, [job, load])

  async function start() {
    const r = await call<Job>("import", { projects: [...picked] })
    if (r.error) return setNote(r.error)
    setPicked(new Set())
    setJob({ ...r, running: true })
  }

  async function remove(name: string) {
    if (sure !== name) return setSure(name)
    setSure("")
    const r = await call("delete", { project: name })
    setNote(r.error ?? "Removed from the index.")
    load()
  }

  function pick(name: string) {
    const next = new Set(picked)
    if (!next.delete(name)) next.add(name)
    setPicked(next)
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center gap-3 flex-wrap">
        <button className="btn btn-primary" onClick={start} disabled={!picked.size || job?.running}>Import selected ({picked.size})</button>
        <span className="text-[12px]" style={{ color: "var(--ink-mut)" }} role="status">{note}</span>
      </div>
      <div className="b-all rounded-[8px] max-h-[380px] overflow-auto">
        <Table head={[["Project"], ["Chats", true], ["Log size", true], ["In pool", true], ["", true]]}>
          {projects.map((p) => (
            <tr key={p.name}>
              <td className={td}>
                <label className="flex items-center gap-2 cursor-pointer" title={p.name}>
                  <input type="checkbox" checked={picked.has(p.name)} disabled={!p.bytes} onChange={() => pick(p.name)} />
                  <span className="mono text-[11.5px] truncate max-w-[260px]">{short(p.name)}</span>
                </label>
              </td>
              <td className={num}>{count(p.chats)}</td>
              <td className={num}>{size(p.bytes)}</td>
              <td className={num}>{count(p.records)}</td>
              <td className={`${td} text-right`}>
                {p.records > 0 && <button className={`btn btn-sm ${sure === p.name ? "btn-danger" : ""}`} onClick={() => remove(p.name)}>{sure === p.name ? "Really remove?" : "Remove"}</button>}
              </td>
            </tr>
          ))}
        </Table>
      </div>
    </div>
  )
}
