const root = document.documentElement;
const theme = document.querySelector<HTMLButtonElement>(".appearance")!;
const sync = () => theme.setAttribute("aria-pressed", String(root.dataset.theme === "dark"));
sync();
function change() {
  root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark";
  try { localStorage.setItem("starlight-theme", root.dataset.theme); } catch {}
  sync();
}
theme.addEventListener("click", async () => {
  if (!document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches) return change();
  // The other theme opens as a circle around the button.
  const { left, top, width, height } = theme.getBoundingClientRect(), x = left+width/2, y = top+height/2;
  root.dataset.switching = "";
  const transition = document.startViewTransition(change);
  await transition.ready.then(() => root.animate(
    { clipPath: [`circle(0 at ${x}px ${y}px)`, `circle(${Math.hypot(Math.max(x,innerWidth-x),Math.max(y,innerHeight-y))}px at ${x}px ${y}px)`] },
    { duration: 520, easing: "cubic-bezier(.6,0,.2,1)", pseudoElement: "::view-transition-new(root)" },
  ), () => {});
  await transition.finished;
  delete root.dataset.switching;
});

const button = document.querySelector<HTMLButtonElement>(".menu-switch");
if (button) {
  const menu = document.getElementById("primary-menu")!;
  const content = document.querySelectorAll<HTMLElement>("main, body > footer");
  const setMenu = (open: boolean) => {
    if (menu.classList.contains("expanded") === open) return;
    menu.classList.toggle("expanded", open);
    content.forEach(element => { element.inert = open; });
    button.setAttribute("aria-expanded", String(open));
    if (open) menu.querySelector("a")?.focus({preventScroll: true});
  };
  button.addEventListener("click", () => setMenu(!menu.classList.contains("expanded")));
  document.addEventListener("click", event => {
    if (!(event.target as Element).closest(".menu-switch")) setMenu(false);
  });
  document.addEventListener("keydown", event => {
    if (event.key === "Escape" && menu.classList.contains("expanded")) {
      setMenu(false);
      button.focus();
    }
  });
  document.addEventListener("focusin", event => {
    if (!(event.target as Element).closest(".lina-nav")) setMenu(false);
  });
  new ResizeObserver(() => {
    if (!button.offsetWidth) setMenu(false);
  }).observe(button);
}
