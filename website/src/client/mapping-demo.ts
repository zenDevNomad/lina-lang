import { Engine } from "./engine";
import { data, pack, workspace } from "../lib/workspace.mjs";

const demo = document.querySelector<HTMLElement>("#example")!;
const open = demo.querySelector<HTMLAnchorElement>("#open-example")!;
const choices = demo.querySelectorAll<HTMLButtonElement>("[data-choice]");
const panels = demo.querySelectorAll<HTMLElement>("[data-demo]");
const correct = demo.querySelector<HTMLElement>('[data-demo="parcel"] .script-source pre')!;
const engine = new Engine();
demo.querySelector<HTMLElement>(".demo-choices")!.hidden = false;

for (const panel of panels) {
  const inputs = [...panel.querySelectorAll("textarea")];
  const script = panel.querySelector<HTMLElement>(".script-source")!;
  const reset = panel.querySelector<HTMLButtonElement>(".reset-demo")!;
  const result = panel.querySelector<HTMLElement>(".demo-response")!;
  const label = panel.querySelector<HTMLElement>(".demo-result h3 span")!;
  const running = panel.querySelector<HTMLElement>(".demo-result small")!;
  const repair = panel.querySelector<HTMLButtonElement>("#repair");
  const preset = script.firstElementChild!;
  const initial = result.cloneNode(true) as HTMLElement;
  const defaultLabel = label.textContent;
  let destination = panel.dataset.url!;
  let timer: number | undefined;
  let revision = 0;

  const select = demo.querySelector<HTMLButtonElement>(`[aria-controls="${panel.id}"]`)!;
  select.onclick = () => {
    choices.forEach(button => button.setAttribute("aria-pressed", String(button === select)));
    panels.forEach(item => item.hidden = item !== panel);
    open.href = destination;
    if (result.ariaBusy === "true" || (repair && !revision)) update();
  };

  function update() {
    const current = ++revision;
    clearTimeout(timer);
    const changed = inputs.some(input => input.value !== input.defaultValue);
    reset.disabled = !changed && script.firstElementChild === preset;
    if (!changed && !repair) {
      // The unedited example also works offline or after a failed engine download.
      open.href = destination = panel.dataset.url!;
      result.replaceChildren(...initial.cloneNode(true).childNodes);
      label.textContent = defaultLabel;
      running.hidden = true;
      result.ariaBusy = "false";
      return;
    }
    const project = workspace(script.textContent!, inputs.map(input =>
      data(input.name, input.value, input.dataset.mime)), [], panel.dataset.file);
    open.href = destination = panel.dataset.url!.split("#")[0] + "#" + pack(project);
    result.ariaBusy = "true";
    timer = window.setTimeout(async () => {
      if (panel.hidden) return;
      running.hidden = false;
      const response = await engine.evaluate(project);
      if (!response || current !== revision) return;
      running.hidden = true;
      const output = result.querySelector("pre")!;
      const error = result.querySelector("p")!;
      output.hidden = !response.ok;
      error.hidden = response.ok;
      if (response.ok) {
        const xml = panel.dataset.demo === "manifest";
        label.textContent = xml ? "XML output" : "JSON output";
        const text = response.output!;
        // Let long XML elements wrap at tag boundaries without changing copied text.
        if (xml) output.replaceChildren(...text.split(/(?<=>)/).flatMap(part => [part, document.createElement("wbr")]));
        else output.textContent = text;
      } else {
        const {code, message} = response.error;
        label.textContent = code === "LC017" ? "Type error" : code === "Browser" ? "Run failed" : "Input error";
        error.querySelector("strong")!.textContent = code;
        error.querySelector("span")!.textContent = message;
      }
      result.ariaBusy = "false";
    }, 140);
  }

  inputs.forEach(input => {
    input.readOnly = false;
    const hint = input.labels![0].querySelector<HTMLElement>(".edit-hint")!;
    hint.onclick = event => {
      event.preventDefault();
      input.focus();
      const weight = input.value.indexOf(",750");
      if (weight !== -1) input.setSelectionRange(weight + 1, weight + 4);
    };
    // Keep multi-row CSV visible in browsers without field-sizing.
    if (!CSS.supports("field-sizing", "content")) {
      input.addEventListener("input", () => { input.rows = Math.max(2, input.value.split("\n").length); });
    }
    input.addEventListener("input", update);
  });
  reset.hidden = false;
  reset.disabled = true;
  reset.onclick = () => {
    inputs.forEach(input => {
      input.value = input.defaultValue;
      input.rows = input.defaultValue.split("\n").length;
    });
    if (repair) {
      script.replaceChildren(preset);
      repair.textContent = "Use p.grams";
      delete panel.dataset.repaired;
    }
    inputs[0].dispatchEvent(new Event("input"));
    inputs[0].focus({preventScroll:true});
  };

  if (repair) {
    repair.hidden = false;
    repair.onclick = () => {
      const fixed = panel.toggleAttribute("data-repaired");
      script.replaceChildren(fixed ? correct.cloneNode(true) : preset);
      repair.textContent = fixed ? "Undo fix" : "Use p.grams";
      update();
    };
  }
}

// Offer reversible edits on the sample rows. Never overwrite a reader’s own CSV.
const csv = demo.querySelector<HTMLTextAreaElement>('[data-demo="parcel"] textarea')!;
const add = demo.querySelector<HTMLButtonElement>("#add-row")!;
const invalid = demo.querySelector<HTMLButtonElement>("#bad-row")!;
const extra = "\n008,2000";
add.parentElement!.hidden = false;
csv.addEventListener("input", () => {
  add.textContent = csv.value.endsWith(extra) ? "Remove row" : "Add a row";
  add.disabled = csv.value.length + extra.length > csv.maxLength && !csv.value.endsWith(extra);
  const sample = csv.value.match(/^007,750g?$/m);
  const hasUnit = sample?.[0].endsWith("g");
  invalid.hidden = !sample || (!hasUnit && csv.value.length >= csv.maxLength);
  invalid.textContent = hasUnit ? "Remove the g" : "Try a bad value";
});
add.onclick = () => {
  csv.value = csv.value.endsWith(extra) ? csv.value.slice(0,-extra.length) : csv.value + extra;
  csv.scrollTop = csv.scrollHeight;
  csv.dispatchEvent(new Event("input"));
};
invalid.onclick = () => {
  csv.value = csv.value.replace(/^007,750g?$/m, row => row.endsWith("g") ? "007,750" : "007,750g");
  csv.dispatchEvent(new Event("input"));
};
