import type { Status } from "./studio"

/** Both model files are served under this name (see the engine's settings file). */
export const SERVED = "sarissio"

export type Snippet = "opencode" | "claude" | "aider" | "cursor" | "webui" | "openai" | "anthropic"

/** Ready-to-copy setup for a client, pointed at this server. */
export function snippet(kind: Snippet, status: Status) {
  const base = `${status.settings.https ? "https" : "http"}://${status.address}`
  const { context } = status.settings
  // The key itself is never put into a snippet; Settings, Network shows it on request.
  const key = status.password ? "YOUR_API_KEY" : "local"
  if (kind === "opencode")
    return JSON.stringify({ provider: { sarissio: { npm: "@ai-sdk/openai-compatible", options: { baseURL: `${base}/v1`, apiKey: key }, models: { [SERVED]: { limit: { context, output: 32768 } } } } } }, null, 2)
  // Programs on Node do not read the system's trusted certificates.
  const trust = status.settings.https ? "NODE_EXTRA_CA_CERTS=$HOME/Downloads/sarissio-ca.pem \\\n" : ""
  if (kind === "claude") return `${trust}ANTHROPIC_BASE_URL=${base} \\\nANTHROPIC_AUTH_TOKEN=${key} \\\nANTHROPIC_MODEL=${SERVED} \\\nclaude`
  if (kind === "aider") return `aider \\\n  --openai-api-base ${base}/v1 \\\n  --openai-api-key ${key} \\\n  --model openai/${SERVED}`
  if (kind === "cursor") return `Cursor Settings > Models\nOverride OpenAI Base URL: ${base}/v1\nOpenAI API key: ${key}\nModel: ${SERVED}\n\n# Cursor calls the address from its own servers, so a home network address\n# only works if it is reachable from the internet.`
  if (kind === "webui") return `API base URL: ${base}/v1\nAPI key: ${key}\nModel: ${SERVED}`
  const path = kind === "openai" ? "/v1/chat/completions" : "/v1/messages"
  const body = `{"model": "${SERVED}",${kind === "anthropic" ? ' "max_tokens": 1024,' : ""} "messages": [{"role": "user", "content": "Say ok"}]}`
  return `curl ${base}${path} \\\n  -H "Content-Type: application/json" \\\n${status.password ? `  -H "Authorization: Bearer ${key}" \\\n` : ""}  -d '${body}'`
}
