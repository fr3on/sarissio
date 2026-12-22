import { Activity, Box, List, Network, Search, Settings, SquareTerminal } from "lucide-react"

/** Every page, in the order of the menu and of the number keys. */
export const PAGES = [
  ["overview", "Overview", Activity],
  ["requests", "Requests", List],
  ["logs", "Logs", SquareTerminal],
  ["search", "Search", Search],
  ["pool", "Shared Pool", Network],
  ["models", "Models", Box],
  ["settings", "Settings", Settings],
] as const
export type Page = (typeof PAGES)[number][0]
