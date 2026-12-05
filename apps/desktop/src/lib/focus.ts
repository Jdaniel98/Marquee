/**
 * Arrow-key focus movement, TV style. Focusable things carry
 * `data-focusable`; each horizontal group carries `data-row`.
 * Left/right moves within a row; up/down jumps to the nearest item in
 * the row above or below.
 */
export function handleArrowNav(e: KeyboardEvent): boolean {
  if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) return false;
  const active = document.activeElement as HTMLElement | null;
  if (active && (active.tagName === "INPUT" || active.tagName === "SELECT" || active.tagName === "TEXTAREA")) {
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") return false;
  }

  const rows = Array.from(document.querySelectorAll<HTMLElement>("[data-row]")).filter((r) => r.offsetParent !== null);
  const itemsOf = (row: HTMLElement) => Array.from(row.querySelectorAll<HTMLElement>("[data-focusable]"));
  const current = active?.closest<HTMLElement>("[data-focusable]") ?? null;
  const row = current?.closest<HTMLElement>("[data-row]") ?? null;

  let target: HTMLElement | undefined;
  if (!current || !row) {
    target = rows[0] ? itemsOf(rows[0])[0] : undefined;
  } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
    const items = itemsOf(row);
    const i = items.indexOf(current);
    target = items[i + (e.key === "ArrowRight" ? 1 : -1)];
  } else {
    const r = rows.indexOf(row) + (e.key === "ArrowDown" ? 1 : -1);
    const next = rows[r];
    if (next) {
      const cx = current.getBoundingClientRect().left + current.offsetWidth / 2;
      let best = Infinity;
      for (const el of itemsOf(next)) {
        const b = el.getBoundingClientRect();
        const d = Math.abs(b.left + b.width / 2 - cx);
        if (d < best) {
          best = d;
          target = el;
        }
      }
    }
  }
  if (!target) return false;
  e.preventDefault();
  target.focus({ preventScroll: true });
  target.scrollIntoView({ behavior: "smooth", block: "nearest", inline: "nearest" });
  return true;
}
