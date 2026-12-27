import type { Status } from "@/lib/studio"

/** The server's state in one word, with its colour. */
export function stateOf(status: Status | null, error: string) {
  if (error || !status) return { key: "unknown", text: error ? "Unreachable" : "Connecting", tone: "var(--idle)" }
  const { engine, gateway } = status.services
  if (status.crash) return { key: "failed", text: "Failed", tone: "var(--err)" }
  if (engine.state === "failed") return { key: "failed", text: "Failed", tone: "var(--err)" }
  if (engine.state === "activating" || engine.state === "deactivating" || (engine.state === "active" && (!status.engine || status.boot)))
    return { key: "starting", text: engine.state === "deactivating" ? "Stopping" : "Starting", tone: "var(--warn)" }
  if (engine.state !== "active") return { key: "stopped", text: "Stopped", tone: "var(--idle)" }
  if (gateway.state !== "active") return { key: "nogateway", text: "Gateway stopped", tone: "var(--warn)" }
  return { key: "running", text: status.engine?.running ? "Running" : "Idle", tone: "var(--ok)" }
}
export type State = ReturnType<typeof stateOf>
