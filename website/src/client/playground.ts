import { Engine, type Project } from "./engine";
import { readDraft, rememberDraft, forgetDraft, flushDraft } from "./draft";
import { setupPanels } from "./panels";
import { createOutput } from "./output";
import { createResources } from "./resources";
import { byId, input, dialog, click, pick } from "./lab-ui";
import { toast, copy, saveFile } from "./feedback";
import { data, pack, unpack, validate, workspace } from "../lib/workspace.mjs";

type Example = {
  id:string; title:string; category:string; topic:string; intro:string; why:string;
  try:string; project:Project;
};
interface Draft { project:Project; title:string; sample?:Example; dirty?:boolean }
const examples: Example[] = JSON.parse(byId("example-data").textContent!);
const base = import.meta.env.BASE_URL.replace(/\/$/,"");
const root = byId("lab");
const auto = byId("auto");
const runButton = byId<HTMLButtonElement>("run");
const engine = new Engine();
let draft: Draft;
let previous: Draft | undefined;
let timer: number | undefined;
let running = false;
let autoRun = true;
const compact = window.matchMedia("(max-width: 56rem)");
let explain = !compact.matches;
const resources = createResources(edit);
const result = createOutput(problem => {
  choosePane("script");
  resources.jump(problem);
});
const editors = [resources.inputs, resources.script, result.editor];
const choosePane = setupPanels(root, () => editors.forEach(editor=>editor.measure()));
const onApple = /Mac|iPhone|iPad/.test(navigator.platform);
document.querySelector<HTMLElement>(".run-key")!.textContent = onApple ? "⌘ ↵" : "Ctrl ↵";
function setRunning(value: boolean) {
  running = value;
  runButton.dataset.running=String(value);
  runButton.querySelector("span")!.textContent = value ? "Stop" : "Run";
  runButton.title = value ? "Stop execution" : "Run script (Ctrl or ⌘ + Enter)";
}
async function run(manual=false) {
  clearTimeout(timer);
  if (manual) choosePane("output");
  setRunning(true);
  result.status("Running…");
  const response = await engine.evaluate(draft.project);
  if (!response) return;
  setRunning(false);
  resources.mark(response.ok ? undefined : response.error);
  result.show(response,manual);
  root.dataset.outcome = response.ok ? "done" : "error";
}
function cancel() {
  clearTimeout(timer);
  engine.cancel();
  setRunning(false);
}
function keepDraft() {
  rememberDraft({ title: draft.title, project: draft.project, example: draft.sample?.id, autoRun });
}
function edit() {
  draft.dirty = true;
  keepDraft();
  root.dataset.outcome = "changed";
  byId("project-name").dataset.dirty = "true";
  cancel();
  result.status(autoRun ? "Editing…" : "Out of date");
  if (autoRun) timer = window.setTimeout(()=>run(),350);
}

function showExplanation() {
  const sample = draft.sample;
  byId("walkthrough").hidden = !sample || !explain;
  byId("explain").setAttribute("aria-pressed",String(!!sample && explain));
  byId("explain").hidden = !sample;
  if (!sample) return;
  byId("sample-title").textContent = sample.title;
  byId("sample-intro").textContent = sample.intro;
  byId("sample-why").textContent = sample.why;
  byId("sample-try").textContent = sample.try;
  byId<HTMLAnchorElement>("sample-link").href=`${base}/${sample.topic}/`;
}
function load(next:Draft, updateAddress=true) {
  cancel();
  if (draft?.dirty) {
    flushDraft();
    previous = draft;
  }
  draft = next;
  byId("project-name").textContent = draft.title;
  byId("project-name").dataset.dirty=String(!!draft.dirty);
  if (updateAddress) history.replaceState(null,"",location.pathname+(draft.sample?"#example="+draft.sample.id:""));
  resources.open(draft.project);
  if (draft.dirty && updateAddress) keepDraft();
  result.reset();
  delete root.dataset.outcome;
  showExplanation();
  choosePane("script");
  if (autoRun) run();
  else result.status("Press Run");
}
function use(sample: Example, address=true) {
  load({title:sample.title, project:structuredClone(sample.project),sample},address);
}
function fromLocation() {
  const params=new URLSearchParams(location.hash.slice(1));
  if (params.has("workspace")) {
    try {
      load({ title:"Shared project",project:unpack(params.get("workspace")) },false);
      return;
    } catch (error) {
      toast((error as Error).message);
    }
  }
  const sample=examples.find(row=>row.id === params.get("example"));
  if (params.has("example") && !sample) toast("Example not found. Opening the first example.");
  use(sample ?? examples[0],false);
}

click("run",()=>{
  if (!running) { run(true); return; }
  cancel();
  result.status("Stopped");
});
click("auto",()=>{
  autoRun=!autoRun;
  if (draft.dirty) keepDraft();
  auto.setAttribute("aria-checked",String(autoRun));
  if (autoRun) run();
  else if (root.dataset.outcome==="changed") { cancel(); result.status("Out of date"); }
});
click("wrap",()=>{
  const wrap=byId("wrap").getAttribute("aria-pressed") !== "true";
  byId("wrap").setAttribute("aria-pressed",String(wrap));
  editors.forEach(editor=>editor.setWrap(wrap));
});
click("explain",()=>{
  explain = !explain;
  showExplanation();
  if (compact.matches) {
    const settings = byId("editor-settings");
    if (explain) settings.addEventListener("toggle", () => byId("hide-guide").focus(), { once: true });
    settings.hidePopover();
  }
});
click("hide-guide",()=>{
  explain = false;
  showExplanation();
  byId(compact.matches ? "show-settings" : "explain").focus();
});
click("reset-sample",()=>use(draft.sample!));
click("next-sample",()=>use(examples[(examples.indexOf(draft.sample!)+1)%examples.length]));
click("keys",()=>dialog("shortcuts").showModal());
click("offline-info",()=>dialog("offline-dialog").showModal());
for (const modal of document.querySelectorAll<HTMLDialogElement>(".lab-dialog")) {
  modal.querySelector<HTMLButtonElement>(".close")!.onclick=()=>modal.close();
  modal.addEventListener("click", event => {
    if (event.target !== modal) return;
    const rect=modal.getBoundingClientRect();
    if (event.clientX<rect.left||event.clientX>rect.right||event.clientY<rect.top||event.clientY>rect.bottom) modal.close();
  });
}

const library=dialog("library");
const query=input("query");
const categories=library.querySelectorAll<HTMLButtonElement>(".categories button");
const rows=library.querySelectorAll<HTMLButtonElement>("[data-id]");
let category="All";
function search() {
  const terms=query.value.trim().toLowerCase().split(/\s+/);
  let count=0;
  rows.forEach((element,i)=>{
    const item=examples[i];
    const haystack=`${item.title} ${item.intro} ${item.why} ${item.topic} ${item.project.script} ${item.project.inputs.map(i=>i.mime)}`.toLowerCase();
    element.hidden = (category!=="All"&&category!==item.category) || !terms.every(term=>haystack.includes(term));
    if (!element.hidden) count++;
  });
  library.querySelector<HTMLElement>(".empty")!.hidden=!!count;
  byId("sample-list").scrollTop=0;
}
categories.forEach(button=>button.onclick=()=>{
  category=button.textContent!.trim();
  categories.forEach(chip=>chip.setAttribute("aria-pressed",String(chip===button)));
  search();
});
rows.forEach((button,index)=>button.onclick=()=>{
  library.close();
  explain=!compact.matches;
  use(examples[index]);
});
query.oninput=search;
query.onkeydown=(e)=>{
  if(e.key==="Enter" && !e.isComposing) {
    e.preventDefault();
    [...rows].find(button=>!button.hidden)?.click();
  }
};
click("examples",()=>{
  query.value="";
  categories[0].click();
  library.showModal();
  query.focus();
});

// Named copies use localStorage only on explicit Save.
const projects=dialog("project-dialog");
const projectName=input("save-name");
const savedKey = "lina.projects";
type Saved = { title:string; project:Project };
function saved(): Saved[] {
  try {
    const list=JSON.parse(localStorage.getItem(savedKey) || "[]");
    return list.map((item:Saved)=>({title:String(item.title),project:validate(item.project)}));
  } catch { return []; }
}
function persist(list:Saved[]) {
  try { localStorage.setItem(savedKey, JSON.stringify(list)); return true; }
  catch {
    projects.close();
    toast("This browser could not save the project. Export a copy instead.");
    return false;
  }
}
function listSaved() {
  byId("saved-items").replaceChildren(...saved().map(item=>{
    const row=document.createElement("div");
    const open=document.createElement("button");
    open.textContent=item.title;
    open.onclick=()=>{projects.close();load(item);};
    const remove=document.createElement("button");
    remove.textContent="Delete";
    remove.setAttribute("aria-label","Delete "+item.title);
    remove.onclick=()=>{
      if(window.confirm(`Delete the saved copy of “${item.title}”?`)) {
        persist(saved().filter(record=>record.title!==item.title));
        listSaved();
      }
    };
    row.append(open,remove);
    return row;
  }));
  byId("restore").hidden=!previous;
}
function openProjects() {
  projectName.value=draft.title;
  listSaved();
  projects.showModal();
  projectName.select();
}
click("projects",openProjects);
byId<HTMLFormElement>("save-form").onsubmit=(event)=>{
  event.preventDefault();
  const title=projectName.value.trim();
  if (!title) { projectName.focus(); return; }
  const list=saved();
  if (list.some(item=>item.title===title) && !window.confirm(`Replace the saved copy of “${title}”?`)) return;
  if (!persist([{title,project:draft.project},...list.filter(item=>item.title!==title)])) return;
  if (draft.dirty) forgetDraft();
  history.replaceState({linaProject:title}, "", location.pathname);
  draft.title=title;
  draft.dirty=false;
  byId("project-name").textContent=title;
  byId("project-name").dataset.dirty="false";
  projects.close();
  toast("Saved in this browser");
};
click("restore",()=>{
  const last=previous!;
  previous=undefined;
  projects.close();
  load(last);
});
click("new",()=>{
  projects.close();
  load({title:"Untitled",project:workspace("output application/json\n---\npayload",[data("payload",{})])});
  resources.script.focus();
});
click("open",()=>{
  projects.close();
  pick(".json,.lina",async file=>{
    const text=await file.text();
    const project=file.name.endsWith(".lina")?workspace(text,[],[],file.name):JSON.parse(text);
    load({title:file.name.replace(/\.(lina|json)$/,""), project:validate(project)});
  });
});
function exportProject() {
  const name=draft.title.replace(/[^\w-]/g,"-").slice(0,72);
  saveFile(new Blob([JSON.stringify(draft.project,null,2)],{type:"application/json"}),name+".json");
}
click("export",()=>{exportProject();projects.close();});
click("share-export",()=>{exportProject();dialog("share-dialog").close();});
const link=input("link");
click("share",()=>{
  let url="";
  try { url=location.origin+location.pathname+"#"+pack(draft.project); } catch {}
  const long=url.length>32000 || !url;
  link.hidden=long;
  byId("copy-link").hidden=long;
  link.value=long?"":url;
  byId("link-note").textContent=long?"This project is too large for a reliable link. Export it as a file instead.":"";
  dialog("share-dialog").showModal();
  if (!long) link.select();
});
click("copy-link",()=>{
  dialog("share-dialog").close();
  copy(link.value,"Project link copied");
});

document.addEventListener("keydown",event=>{
  if (!event.metaKey && !event.ctrlKey || document.querySelector("dialog[open]")) return;
  if (event.key==="Enter") {
    event.preventDefault();
    run(true);
  } else if (event.key.toLowerCase()==="s") {
    event.preventDefault();
    openProjects();
  }
},true);
function start() {
  const recovery = readDraft();
  if (recovery) {
    const sample = examples.find(item => item.id === recovery.example);
    const recovered = {title:recovery.title, project:recovery.project, sample, dirty:true};
    if (recovery.current) {
      autoRun = recovery.autoRun;
      auto.setAttribute("aria-checked",String(autoRun));
      load(recovered,false);
      toast("Draft restored in this tab");
      return;
    }
    previous = recovered;
  }
  const named = history.state?.linaProject;
  const project = named && saved().find(item => item.title === named);
  if (project) load(project,false);
  else fromLocation();
}
window.addEventListener("hashchange",fromLocation);
start();
