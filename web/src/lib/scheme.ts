import type { Status } from "@/lib/studio"

export const scheme = (status: Status) => (status.settings.https ? "https" : "http")
