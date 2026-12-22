export function setupPanels(lab: HTMLElement, measure: () => void) {
  const panels = document.getElementById("panels")!;
  const sections = ["inputs","script","output"];
  const switches = lab.querySelectorAll<HTMLButtonElement>("[data-switch]");
  const mobile = window.matchMedia("(max-width: 56rem)");
  const settings = document.getElementById("editor-settings")!;
  const background = document.querySelectorAll<HTMLElement>(
    ".site-top, .lab > :not(.lab-bar), .lab-bar button:not(#show-settings, #editor-settings button)"
  );
  function blockEditor(open: boolean) {
    background.forEach(element => { element.inert = open; });
  }
  // Block immediately on open. On dismissal, WebKit can synthesize a click
  // on the underlying tab between beforetoggle and toggle.
  settings.addEventListener("beforetoggle", event => {
    if (event.newState === "open") blockEditor(true);
  });
  settings.addEventListener("toggle", () => blockEditor(settings.matches(":popover-open")));
  const updateSettings = () => {
    settings.toggleAttribute("popover", mobile.matches);
    if (!mobile.matches) blockEditor(false);
  };
  updateSettings();
  mobile.addEventListener("change", updateSettings);
  const choose = (key: string) => {
    lab.dataset.pane = key;
    switches.forEach(btn => btn.setAttribute("aria-pressed", String(btn.dataset.switch === key)));
    measure();
  };
  switches.forEach(btn => btn.addEventListener("click", () => choose(btn.dataset.switch!)));
  document.getElementById("expand-result")!.onclick = () => {
    choose("output");
    lab.querySelector<HTMLButtonElement>('[data-switch="output"]')!.focus();
  };
  let focus = "";
  function expand(name: string) {
    focus = focus === name ? "" : name;
    panels.dataset.focus = focus;
    for (const section of sections) {
      const control = document.getElementById("focus-"+section)!;
      control.setAttribute("aria-pressed",String(section === focus));
      const label = focus === section ? "Show all panels" : "Expand "+section;
      control.setAttribute("aria-label",label);
      control.title = label;
    }
    measure();
  }
  sections.forEach(key => document.getElementById("focus-"+key)!.onclick = () => expand(key));
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && focus && !document.querySelector("dialog[open]")) expand(focus);
  });
  mobile.addEventListener("change", () => { if (focus) expand(focus); });
  const shares = {left:31,right:30};
  for (const divider of panels.querySelectorAll<HTMLElement>(".divider")) {
    const key = divider.dataset.side as "left" | "right";
    const direction = key === "left" ? 1 : -1;
    const max = () => 76 - shares[key === "left" ? "right" : "left"];
    const resize = (width: number) => {
      shares[key] = Math.min(max(), Math.max(19, width));
      panels.style.setProperty("--"+key, shares[key]+"%");
      divider.setAttribute("aria-valuenow",String(Math.round(shares[key])));
      measure();
    };
    divider.onpointerdown = (event) => {
      event.preventDefault();
      divider.setPointerCapture(event.pointerId);
      const start = event.clientX, initial = shares[key];
      divider.classList.add("dragging");
      divider.onpointermove = (next) => {
        resize(initial + direction*100*(next.clientX - start)/panels.clientWidth);
      };
      divider.onlostpointercapture = () => {
        divider.classList.remove("dragging");
        divider.onpointermove = null;
      };
    };
    divider.onkeydown = (event) => {
      if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault();
        resize(shares[key] + direction*(event.key === "ArrowLeft" ? -2 : 2));
      }
    };
    divider.ondblclick = () => resize(key === "left" ? 31 : 30);
  }
  return (key:string) => {
    if (focus && focus !== key) expand(focus);
    choose(key);
  };
}
