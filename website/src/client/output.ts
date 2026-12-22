import { Editor } from "./editor";
import { renderTree } from "./result-tree";
import { compare } from "./comparison";
import { byId, click, format, size, download } from "./lab-ui";
import { copy } from "./feedback";
import type { Problem, Resource, Result } from "./engine";

export function createOutput(jump: (problem: Problem) => void) {
  const editor = new Editor({parent:byId("result-editor"), label:"Result",readOnly:true});
  const tree = byId("tree"), issue = byId("issue"), log = byId("console");
  const treeButton = byId<HTMLButtonElement>("view-tree");
  const pin = byId<HTMLButtonElement>("pin-output");
  const changes = byId("changes");
  const tabs = ["result","changes","tree","console"];
  let pinned: Resource | undefined;
  function updatePin() {
    pin.disabled = !output && !pinned;
    pin.setAttribute("aria-pressed",String(!!pinned));
    pin.title = pinned ? "Unpin comparison result" : "Pin result for comparison";
    pin.setAttribute("aria-label",pin.title);
    byId("view-changes").hidden = !pinned;
    byId<HTMLButtonElement>("view-changes").disabled = !output;
    changes.replaceChildren();
  }
  const status = (text: string, tone = "") => {
    byId("status").textContent = text;
    byId("status").dataset.tone = tone;
  };
  let output: Resource | undefined;
  let active = "result";
  function select(view: string) {
    active = view;
    const label = view === "result" ? "Output" : byId("view-"+view).firstChild!.textContent!.trim();
    byId("preview-label").textContent = view === "result" ? "Expand" : label;
    byId("expand-result").setAttribute("aria-label","Expand " + label.toLowerCase());
    for (const id of tabs) byId("view-"+id).setAttribute("aria-pressed", String(id === active));
    byId("result-editor").hidden = view !== "result" || !output;
    issue.hidden = view !== "result" || !!output;
    tree.hidden = view !== "tree";
    changes.hidden = view !== "changes";
    if (view === "changes" && pinned && output && !changes.hasChildNodes()) changes.replaceChildren(...compare(pinned,output));
    log.hidden = view !== "console";
    if (view === "tree" && output && !tree.hasChildNodes()) renderTree(tree,output.text);
    editor.measure();
  }
  for (const id of tabs) click("view-"+id, () => select(id));
  click("pin-output", () => {
    pinned = pinned ? undefined : output;
    updatePin();
    select(pinned ? "changes" : "result");
  });
  click("copy-output", () => { if (output) copy(output.text, "Output copied"); });
  click("download-output", () => { if (output) download(output); });
  function show(result: Result, manual: boolean) {
    const logs = [...result.warnings, ...result.logs];
    log.textContent = logs.join("\n") || "No messages. Use log(\"label\", value) in your script to inspect a value here.";
    byId("log-count").textContent = logs.length ? String(logs.length) : "";
    byId("copy-output").toggleAttribute("disabled", !result.ok);
    byId("download-output").toggleAttribute("disabled", !result.ok);
    tree.replaceChildren();
    treeButton.disabled = true;
    if (result.ok) {
      const binary = result.outputBase64 != null;
      const text = result.outputBase64 ?? result.output ?? "";
      const type = format(result.mime);
      output = {text, binary, mime:result.mime, name:"result"+(type?.extensions[0] ?? (binary ? ".bin" : ".txt"))};
      const language = binary ? "" : result.mime;
      byId("output-format").textContent = (type?.name.toUpperCase() ?? result.mime) + (binary ? " · Base64" : "");
      byId("output-size").textContent = size(text,binary);
      const time = result.elapsed === undefined ? "" : ` · ${result.elapsed < 1 ? "<1" : result.elapsed.toFixed(1)} ms`;
      status(`Done${time}`, "good");
      treeButton.disabled = type?.name !== "json" || text.length > 256000;
      treeButton.title = treeButton.disabled ? "Tree view is available for JSON results up to 256k characters" : "View the JSON tree";
      editor.show("result", text,language);
    } else {
      output = undefined;
      const { error } = result;
      status(`Error · ${error.code}`,"error");
      byId("issue-title").textContent = error.message;
      const heading = `error[${error.code}]: ${error.message}\n`;
      const details = error.rendered.startsWith(heading) ? error.rendered.slice(heading.length) : error.rendered;
      const diagnostic = byId("diagnostic");
      diagnostic.textContent = details === error.message ? "" : details.trimEnd();
      diagnostic.hidden = !diagnostic.textContent;
      const help = byId<HTMLAnchorElement>("error-help");
      help.hidden = !/^L[A-Z]\d{3}$/.test(error.code);
      help.hash = error.code.toLowerCase();
      help.querySelector("span")!.textContent = "About " + error.code;
      byId("jump").hidden = !error.line;
      if (error.line) {
        byId("jump").textContent = "Go to line " + error.line;
        click("jump", () => jump(error));
      }
      byId("output-format").textContent = "";
      byId("output-size").textContent = "";
    }
    updatePin();
    select(!result.ok || (active === "tree" && treeButton.disabled) || (manual && active === "console" && !logs.length) ? "result" : active);
  }
  function reset() {
    output = undefined;
    pinned = undefined;
    updatePin();
    byId("copy-output").toggleAttribute("disabled", true);
    byId("download-output").toggleAttribute("disabled",true);
    treeButton.disabled = true;
    tree.replaceChildren();
    log.textContent = "Run the script to see messages.";
    for (const id of ["output-format","output-size","log-count","diagnostic","issue-title"]) byId(id).textContent="";
    editor.show("result","","");
    select("result");
    issue.hidden = true;
    byId("result-editor").hidden = false;
  }
  return {editor, show, status, reset};
}
