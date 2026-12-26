import { Activity, Box, FolderOpen, List, Network, Search, Settings, SquareTerminal, Waypoints } from "lucide-react"

/** Every page, in the order of the menu and of the number keys. */
export const PAGES = [
  ["overview", "Overview", Activity],
  ["requests", "Requests", List],
  ["logs", "Logs", SquareTerminal],
  ["search", "Search", Search],
  ["projects", "Projects", FolderOpen],
  ["pool", "Shared Pool", Network],
  ["map", "Graph Map", Waypoints],
  ["models", "Models", Box],
  ["settings", "Settings", Settings],
] as const
export type Page = (typeof PAGES)[number][0]

/** The pages listed in the menus and reached by number keys. The map is opened from the pool. */
export const MENU = PAGES.filter(([id]) => id !== "map")
