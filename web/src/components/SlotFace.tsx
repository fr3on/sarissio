/** The agent in a slot: asleep while the slot is free, awake and blinking while it runs. */
export function SlotFace({ awake }: { awake: boolean }) {
  return (
    <svg width={awake ? 18 : 30} height={awake ? 20 : 28} viewBox={awake ? "4 0 24 31" : "3 0 34 31"} className="shrink-0" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
      <rect x="5" y="9" width="22" height="20" rx="7" />
      {awake ? (
        <>
          <g className="face-blink" fill="currentColor" stroke="none">
            <circle cx="12" cy="19" r="2" />
            <circle cx="20" cy="19" r="2" />
          </g>
          <path d="M16 9V4" />
          <circle cx="16" cy="3.5" r="2" fill="currentColor" stroke="none" />
        </>
      ) : (
        <>
          <path d="M10 19q2 2 4 0M18 19q2 2 4 0" />
          <g className="mono" fill="currentColor" stroke="none" fontSize="10">
            <text className="face-z" x="28" y="12">z</text>
            <text className="face-z" x="28" y="12" style={{ animationDelay: "1.2s" }}>z</text>
          </g>
        </>
      )}
    </svg>
  )
}
