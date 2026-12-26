/** Previous and next over a long list, with where you are in it. */
export function Pager({ page, size, total, go }: { page: number; size: number; total: number; go: (page: number) => void }) {
  const pages = Math.ceil(total / size)
  if (pages < 2) return null
  return (
    <nav className="pager" aria-label="Pages">
      <span>{page * size + 1}–{Math.min(total, (page + 1) * size)} of {total}</span>
      <button className="btn btn-sm" disabled={page === 0} onClick={() => go(page - 1)}>Previous</button>
      <button className="btn btn-sm" disabled={page >= pages - 1} onClick={() => go(page + 1)}>Next</button>
    </nav>
  )
}
