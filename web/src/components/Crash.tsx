import { Component, type ReactNode } from "react"

/** A fault in the page is said, with a way back, instead of leaving a blank screen. */
export class Crash extends Component<{ children: ReactNode }, { error: string }> {
  state = { error: "" }

  static getDerivedStateFromError(error: unknown) {
    return { error: String(error) }
  }

  render() {
    if (!this.state.error) return this.props.children
    return (
      <div className="p-8 max-w-[560px] text-[13px] flex flex-col items-start gap-3">
        <h1 className="text-[18px] font-semibold m-0">This page hit an error</h1>
        <pre className="mono text-[12px] m-0 whitespace-pre-wrap" style={{ color: "var(--err)" }}>{this.state.error}</pre>
        <button className="btn" onClick={() => location.reload()}>Reload</button>
      </div>
    )
  }
}
