/** Choices kept in this browser. */
export const pref = {
  get: (name: string, otherwise: string) => localStorage.getItem(name) ?? otherwise,
  set: (name: string, value: string) => (localStorage.setItem(name, value), dispatchEvent(new Event("prefs"))),
}

/** The time zone times are shown in; none is the browser's own. */
export const zone = () => localStorage.getItem("tz") || undefined
export const ZONES = ["", "UTC", "America/New_York", "America/Los_Angeles", "Europe/London", "Europe/Berlin", "Africa/Cairo", "Asia/Riyadh", "Asia/Dubai", "Asia/Kolkata", "Asia/Tokyo"]
