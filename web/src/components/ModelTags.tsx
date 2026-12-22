import { Eye, HardDrive, Layers, Lightbulb, ScanText } from "lucide-react"
import type { ReactNode } from "react"

export type Tagged = { task: string; vision: boolean; reasoning: boolean; base: string }

const PLAIN = { background: "var(--bg-hover)", color: "var(--ink)" }
const LOCAL = { background: "color-mix(in srgb, #16a34a 12%, transparent)", color: "light-dark(#15803d, #86efac)" }
const ACCENT = { background: "color-mix(in srgb, #7c3aed 11%, transparent)", color: "light-dark(#5b21b6, #c4b5fd)" }

/** "image-text-to-text" as Hugging Face words it: "Image Text To Text". */
const titled = (task: string) => task.split("-").map((w) => w.charAt(0).toUpperCase() + w.slice(1)).join(" ")

function Tag({ icon, tone = PLAIN, children }: { icon: ReactNode; tone?: typeof PLAIN; children: ReactNode }) {
  return <span className="inline-flex items-center gap-1.5 h-[22px] px-2 rounded-full text-[11px] font-medium whitespace-nowrap" style={tone}>{icon}{children}</span>
}

export function ModelTags({ model, local }: { model: Tagged; local?: boolean }) {
  if (!local && !model.task && !model.vision && !model.reasoning && !model.base) return null
  return (
    <div className="flex items-center gap-1.5 flex-wrap mt-2">
      {local && <Tag icon={<HardDrive size={12} />} tone={LOCAL}>Local</Tag>}
      {model.task && <Tag icon={<ScanText size={12} />}>{titled(model.task)}</Tag>}
      {model.vision && <Tag icon={<Eye size={12} />} tone={ACCENT}>Vision</Tag>}
      {model.reasoning && <Tag icon={<Lightbulb size={12} />} tone={ACCENT}>Reasoning</Tag>}
      {model.base && <Tag icon={<Layers size={12} />}><span style={{ color: "var(--ink-mut)" }}>Base</span> {model.base}</Tag>}
    </div>
  )
}
