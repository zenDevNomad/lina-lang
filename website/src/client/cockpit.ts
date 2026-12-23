/** Needles and counters start from zero each time the dashboard comes into view. */
export function instruments(dials: HTMLElement[]) {
  const watcher = new IntersectionObserver(entries => {
    for (const { target, isIntersecting } of entries) target.toggleAttribute("data-on",isIntersecting);
  },{threshold:.35});
  for (const dial of dials) {
    dial.dataset.waiting = "";
    watcher.observe(dial);
  }
}

const drum = " ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.+";

/** A split-flap board. Every cell turns through the drum until it shows its own letter. */
export function board(element: HTMLElement) {
  const rows = [...element.querySelectorAll<HTMLElement>("li")];
  const cells = new Map(rows.map(row => [row,[...row.querySelectorAll<HTMLElement>("i")].map(cell => ({cell,final:cell.textContent!}))]));
  const running = new WeakMap<HTMLElement,number>();
  function turn(row: HTMLElement, reach: number, delay = 0) {
    cancelAnimationFrame(running.get(row) ?? 0);
    const flaps = cells.get(row)!.map(({cell,final},i) => {
      const goal = Math.max(0,drum.indexOf(final));
      return { cell, final, goal, turns: final === " " ? Math.ceil(reach/3) : reach, start: delay+i*34, shown: -1 };
    });
    let begin = 0;
    const tick = (now: number) => {
      begin ||= now;
      let left = false;
      for (const flap of flaps) {
        const at = Math.floor((now-begin-flap.start)/46);
        if (at < flap.turns) left = true;
        const n = Math.min(flap.turns,Math.max(0,at));
        if (n === flap.shown) continue;
        flap.shown = n;
        flap.cell.textContent = n === flap.turns ? flap.final : drum[(flap.goal-flap.turns+n+drum.length*2)%drum.length];
        // Restart the fold without a layout: the two keyframe sets are identical.
        flap.cell.dataset.flip = n%2 ? "a" : "b";
      }
      if (left) running.set(row,requestAnimationFrame(tick));
    };
    running.set(row,requestAnimationFrame(tick));
  }
  for (const row of rows) {
    for (const {cell} of cells.get(row)!) cell.textContent = " ";
    row.addEventListener("pointerenter", event => { if (event.pointerType !== "touch") turn(row,5); });
  }
  const watcher = new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting) return;
    watcher.disconnect();
    rows.forEach((row,i) => turn(row,13,i*110));
  },{threshold:.25});
  watcher.observe(element);
}
