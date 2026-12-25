import { Fragment, useState, type ReactNode } from "react"
import { copyText } from "@/lib/api"

/** A model card's markdown, as far as cards use it. Everything becomes React elements, never
 *  HTML, so whatever a card holds is shown as text; links go to web addresses only. */
export function Markdown({ text }: { text: string }) {
  return <div className="md-doc">{blocks(text.split("\n"))}</div>
}

/** A block of commands or code, with a button that copies it. */
function Block({ text }: { text: string }) {
  const [said, setSaid] = useState("Copy")
  const copy = () =>
    copyText(text).then(
      () => (setSaid("Copied"), setTimeout(() => setSaid("Copy"), 2000)),
      () => setSaid("Select it"),
    )
  return (
    <div className="md-block">
      <pre><code>{text}</code></pre>
      <button type="button" className="btn btn-sm" onClick={copy}>{said}</button>
    </div>
  )
}

/** The lines `key: value` at the top of a card, and the card without that header. */
export function frontMatter(card: string) {
  const found = /^---\r?\n([\s\S]*?)\r?\n---\r?\n/.exec(card)
  const fields: Record<string, string> = {}
  for (const line of found?.[1].split("\n") ?? []) {
    const at = /^([\w-]+):\s*(\S.*)$/.exec(line.trim())
    if (at) fields[at[1]] = at[2]
  }
  return { fields, body: found ? card.slice(found[0].length) : card }
}

function inline(text: string): ReactNode {
  // Code first: what is inside backticks is not read further.
  return text.split(/(`[^`]+`|\*\*[^*]+\*\*|\[[^[\]]*\]\([^)\s]+\))/).map((part, i) => {
    if (part.startsWith("`") && part.length > 2) return <code key={i}>{part.slice(1, -1)}</code>
    if (/^\*\*[^*]+\*\*$/.test(part)) return <strong key={i}>{inline(part.slice(2, -2))}</strong>
    const link = /^\[([^\]]*)\]\(([^)\s]+)\)$/.exec(part)
    if (!link) return <Fragment key={i}>{part}</Fragment>
    if (!/^https?:\/\//.test(link[2])) return <Fragment key={i}>{inline(link[1])}</Fragment>
    return <a key={i} href={link[2]} target="_blank" rel="noreferrer" style={{ textDecoration: "underline" }}>{inline(link[1])}</a>
  })
}

const STARTS = /^(#{1,3} |```|[-*] |\d+\. |> |\|)/

function blocks(lines: string[]) {
  const out: ReactNode[] = []
  let i = 0
  const take = (wanted: (line: string) => boolean) => {
    const from = i
    while (i < lines.length && wanted(lines[i])) i++
    return lines.slice(from, i)
  }
  while (i < lines.length) {
    const line = lines[i]
    const key = i
    const heading = /^(#{1,3}) (.*)/.exec(line)
    if (!line.trim()) i++
    else if (heading) {
      const Tag = `h${heading[1].length}` as "h1" | "h2" | "h3"
      out.push(<Tag key={key}>{inline(heading[2])}</Tag>)
      i++
    } else if (line.startsWith("```")) {
      i++
      const code = take((l) => !l.startsWith("```"))
      i++
      out.push(<Block key={key} text={code.join("\n")} />)
    } else if (/^([-*]|\d+\.) /.test(line)) {
      const items: string[] = []
      for (const l of take((l) => /^(([-*]|\d+\.) |\s+\S)/.test(l))) {
        if (/^\s/.test(l)) items[items.length - 1] += ` ${l.trim()}`
        else items.push(l.replace(/^([-*]|\d+\.) /, ""))
      }
      out.push(<ul key={key}>{items.map((item, n) => <li key={n}>{inline(item)}</li>)}</ul>)
    } else if (line.startsWith("> ")) {
      out.push(<blockquote key={key}>{inline(take((l) => l.startsWith(">")).map((l) => l.replace(/^> ?/, "")).join(" "))}</blockquote>)
    } else if (line.startsWith("|")) {
      const rows = take((l) => l.startsWith("|")).filter((l) => !/^[|\s:-]+$/.test(l))
        .map((l) => l.replace(/^\||\|\s*$/g, "").split("|").map((c) => c.trim()))
      const [head, ...body] = rows
      out.push(
        <table key={key}>
          {head?.some(Boolean) && <thead><tr>{head.map((c, n) => <th key={n}>{inline(c)}</th>)}</tr></thead>}
          <tbody>{body.map((row, r) => <tr key={r}>{row.map((c, n) => <td key={n}>{inline(c)}</td>)}</tr>)}</tbody>
        </table>,
      )
    } else {
      // The first line is taken whatever it is, so the reader always moves on.
      i++
      out.push(<p key={key}>{inline([line, ...take((l) => !!l.trim() && !STARTS.test(l))].join(" "))}</p>)
    }
  }
  return out
}
