import { useState } from "react"
import { SERVED, snippet, type Snippet } from "@/lib/agents"
import type { Status } from "@/lib/studio"

const AGENTS: { id: Snippet | "codex"; name: string; mark: string; about: string; use: string }[] = [
  { id: "opencode", name: "opencode", mark: "oc", about: "Coding agent for the terminal.", use: "Add this to ~/.config/opencode/opencode.json." },
  { id: "claude", name: "Claude Code", mark: "CC", about: "Through the Anthropic-style address.", use: "Run this in your project folder." },
  { id: "aider", name: "Aider", mark: "Ai", about: "Pair programming in the terminal.", use: "Run this in your project folder." },
  { id: "cursor", name: "Cursor", mark: "Cu", about: "Editor. Needs an address it can reach from outside.", use: "Enter these in Cursor's model settings." },
  { id: "webui", name: "Open WebUI", mark: "OW", about: "Chat in the browser.", use: "In Open WebUI, add an OpenAI API connection with these." },
  { id: "openai", name: "OpenAI API", mark: "{}", about: "Any client that speaks it.", use: "A first request to try." },
  { id: "anthropic", name: "Anthropic API", mark: "</>", about: "Any client that speaks it.", use: "A first request to try." },
  { id: "codex", name: "Codex CLI", mark: "Cx", about: "Through the Responses API.", use: "Add this to ~/.codex/config.toml." },
]

function codex(status: Status) {
  const base = `${status.settings.https ? "https" : "http"}://${status.address}`
  // Newer Codex offers a web search tool the engine refuses.
  const key = status.password ? `\nenv_key = "SARISSIO_API_KEY"  # export it with your API key` : ""
  return `model = "${SERVED}"\nmodel_provider = "sarissio"\nweb_search = "disabled"\n\n[model_providers.sarissio]\nname = "Sarissio"\nbase_url = "${base}/v1"\nwire_api = "responses"${key}`
}

/** Pick your app, copy its setup. */
export function AgentGrid({ status, copy }: { status: Status; copy: (text: string, note: string) => void }) {
  const [picked, setPicked] = useState<Snippet | "codex">("opencode")
  const agent = AGENTS.find((a) => a.id === picked)!
  const code = picked === "codex" ? codex(status) : snippet(picked, status)
  return (
    <div className="b-all rounded-[10px] overflow-hidden" style={{ background: "var(--bg-canvas)" }}>
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-px" style={{ background: "var(--line)" }}>
        {AGENTS.map((a) => (
          <button key={a.id} aria-pressed={a.id === picked} onClick={() => setPicked(a.id)}
            className="flex flex-col items-start gap-2 p-3 border-0 text-left cursor-pointer"
            style={{ background: a.id === picked ? "var(--bg-hover)" : "var(--bg-canvas)", color: "var(--ink)", boxShadow: a.id === picked ? "inset 0 0 0 1.5px var(--ink)" : undefined }}>
            <span className="flex items-center gap-2">
              <span className="w-[24px] h-[24px] rounded-[6px] b-all flex items-center justify-center mono text-[9.5px] font-semibold shrink-0">{a.mark}</span>
              <span className="text-[12.5px] font-medium">{a.name}</span>
            </span>
            <span className="text-[11.5px] leading-snug" style={{ color: "var(--ink-mut)" }}>{a.about}</span>
          </button>
        ))}
      </div>
      <div className="b-t p-3.5">
        <div className="flex items-center justify-between gap-3 mb-2">
          <span className="text-[12px]" style={{ color: "var(--ink-sec)" }}>{agent.use}</span>
          <button className="btn btn-sm shrink-0" onClick={() => copy(code, `Copied ${agent.name} setup`)}>Copy</button>
        </div>
        <pre className="p-3 rounded-[7px] b-all mono text-[11.5px] leading-[1.65] max-h-[230px] overflow-auto m-0" style={{ background: "var(--bg-subtle)" }}>{code}</pre>
      </div>
    </div>
  )
}
