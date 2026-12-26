import basics from "../lessons/basics.mjs";
import { lessons } from "../lessons/index.mjs";
import { matches, projectFor, target } from "../lessons/cases.mjs";
import { pack } from "../lib/workspace.mjs";
import { Engine, type Result, type Project, type Resource } from "./engine";
import { Editor } from "./editor";
import { byId, click, dialog, format } from "./lab-ui";
import { toast } from "./feedback";

const base = import.meta.env.BASE_URL.replace(/\/$/, "");
const store = "lina.tour.orders";
// The basics have new exercises at the same lesson URLs.
const progressKey = (id: string) => basics.lessons.some(l => l.id === id) ? `basics/${id}` : id;
const engine = new Engine();
const directory = dialog("directory"), solution = dialog("solution"), erase = dialog("erase");
const program = new Editor({parent:byId("program"), label:"Your Lina script", onEdit:edit});
const source = new Editor({parent:byId("data-view"), label:"Lesson input", readOnly:true});
const drafts = new Map<string,string>();
const completed = new Set<string>();
const lessonIndex = (id: string) => lessons.findIndex(l => l.id === id);
let index = 0, ticket = 0, debounce = 0;
let lesson = lessons[index];
let project: Project;
let latest: Result | undefined;
let goal = false;
let durable = true;

function temporary() {
  durable = false;
  byId("memory").textContent = "Storage is unavailable. Progress lasts until you leave this page.";
}

try {
  const prior = JSON.parse(localStorage.getItem(store) || "{}");
  for (const {id} of lessons) {
    const key = progressKey(id);
    if (Array.isArray(prior.done) && prior.done.includes(key)) completed.add(id);
    if (typeof prior.drafts?.[key] === "string") drafts.set(id,prior.drafts[key]);
  }
  index = Math.max(0,lessonIndex(prior.last));
} catch { temporary(); }

function save() {
  if (!durable) return;
  try {
    localStorage.setItem(store,JSON.stringify({
      last:lesson.id,
      done:[...completed].map(progressKey),
      drafts:Object.fromEntries([...drafts].map(([id,text]) => [progressKey(id),text])),
    }));
  } catch {
    temporary();
    toast("Progress lasts until you leave this page. Storage is unavailable.");
  }
}

function rich(id:string, text:string) {
  const el = byId(id);
  el.replaceChildren();
  text.split("`").forEach((value,i) => {
    if (i%2 === 0) el.append(value);
    else {
      const code = document.createElement("code");
      code.textContent = value;
      el.append(code);
    }
  });
}

function updateProgress() {
  byId("completed").textContent = `${completed.size} of ${lessons.length} complete`;
  for (const mark of document.querySelectorAll<HTMLElement>("[data-stage]")) {
    mark.classList.toggle("passed",completed.has(mark.dataset.stage!));
    mark.classList.toggle("current",mark.dataset.stage === lesson.id);
  }
  for (const row of directory.querySelectorAll<HTMLElement>("[data-lesson]")) {
    if (row.dataset.lesson === lesson.id) row.setAttribute("aria-current","step");
    else row.removeAttribute("aria-current");
    row.querySelector<HTMLElement>(".done-icon")!.hidden = !completed.has(row.dataset.lesson!);
  }
}

function go(i:number) {
  if (lessons[i]) location.hash = lessons[i].id;
}
function toggleHint(on:boolean) {
  byId("hint").setAttribute("aria-expanded",String(on));
  byId("hint-text").hidden = !on;
  byId("hint").querySelector("span")!.textContent = on ? "Hide hint" : "Get a hint";
}
function linkProject() {
  const link = byId<HTMLAnchorElement>("experiment");
  try { link.href = base+"/playground/#"+pack(project); }
  catch { link.removeAttribute("href"); }
}
function selectTab(i:number, item?:Resource) {
  for (const [j,tab] of byId("sources").querySelectorAll("button").entries()) tab.setAttribute("aria-pressed",String(i === j));
  byId("program").hidden = Boolean(item);
  byId("fixture").hidden = !item;
  if (item) {
    const mime = item.mime ?? (item.name.endsWith(".lina") ? "lina" : "application/json");
    const fileType = format(mime)?.name.toUpperCase() ?? "Lina";
    byId("fixture-name").textContent = fileType+" · Read only";
    source.show("tab-"+i,item.text,mime,"Read-only "+item.name);
  } else program.measure();
}
function tabs() {
  const box = byId("sources");
  box.replaceChildren();
  [undefined,...project.inputs,...project.files].forEach((item,i) => {
    const tab = document.createElement("button");
    tab.textContent = item?.name ?? "Script";
    tab.onclick = () => selectTab(i,item);
    box.append(tab);
  });
  selectTab(0);
}

function show(i:number, navigate = true) {
  index = i;
  lesson = lessons[index];
  project = projectFor(lesson,drafts.get(lesson.id) ?? lesson.starter);
  document.title = lesson.title+" · Lina tutorial";
  byId("lesson-title").textContent = lesson.title;
  byId("step").textContent = (index+1).toString().padStart(2,"0");
  byId("chapter").textContent = lesson.chapter;
  byId<HTMLButtonElement>("prev").disabled = index === 0;
  byId<HTMLButtonElement>("next").disabled = index === lessons.length-1;
  const uses = byId<HTMLAnchorElement>("uses");
  uses.hidden = !lesson.uses;
  if (lesson.uses) {
    const [module, name] = lesson.uses.split("/");
    uses.hash = module+"/"+encodeURIComponent(name);
    uses.querySelector("code")!.textContent = name;
  }
  byId("jump-lessons").hidden = index !== 0;
  byId("program").classList.toggle("compact",lesson.unit === 0 && !lesson.starter.includes("\n"));
  rich("intro",lesson.intro);
  rich("concept",lesson.concept);
  rich("assignment",lesson.task);
  rich("hint-text",lesson.hint);
  toggleHint(false);
  rich("reason",lesson.why);
  byId("answer-code").textContent = lesson.solution;
  tabs();
  program.clearHistory();
  program.show(lesson.id,project.script,"lina");
  linkProject();
  updateProgress();
  save();
  if (navigate) {
    window.scrollTo(0,0);
    byId("lesson-title").focus({preventScroll:true});
  }
  schedule(0);
}

function edit(text:string) {
  project.script = text;
  if (completed.delete(lesson.id)) updateProgress();
  if (text === lesson.starter) drafts.delete(lesson.id);
  else drafts.set(lesson.id,text);
  save();
  linkProject();
  schedule(240);
}
function schedule(delay:number) {
  clearTimeout(debounce);
  ++ticket;
  engine.cancel();
  program.mark();
  byId("response").hidden = true;
  byId<HTMLButtonElement>("check").disabled = false;
  latest = undefined;
  display(false);
  status("Running…");
  debounce = window.setTimeout(() => evaluate(false),delay);
}
function status(text:string, mode = "") {
  byId("live").dataset.mode = mode;
  byId("live").querySelector("span")!.textContent = text;
}
function output(result?:Result) {
  if (!result) return "";
  return result.ok ? (result.output ?? "") : result.error.rendered;
}
function display(showGoal:boolean) {
  goal = showGoal;
  byId("goal-tab").setAttribute("aria-pressed",String(goal));
  byId("result-tab").setAttribute("aria-pressed",String(!goal));
  byId("result").textContent = goal ? target(lesson) : output(latest);
  byId("result").classList.toggle("failed",Boolean(!goal && latest && !latest.ok));
  const logs = latest ? [...latest.logs,...latest.warnings] : [];
  byId("log").hidden = goal || logs.length === 0;
  byId("log").textContent = logs.join("\n");
  byId("result-panel").scrollTo(0,0);
}
function feedback(ok:boolean,title:string,message:string) {
  const section = byId("response");
  section.hidden = false;
  section.classList.toggle("success",ok);
  byId("verdict").textContent = title;
  rich("explanation",message);
  byId("retry").hidden = true;
  byId<HTMLDetailsElement>("retry").open = false;
  byId("continue").hidden = !ok;
  byId("verdict").focus({preventScroll:true});
  section.scrollIntoView({block:"nearest"});
}
function failure(i:number,result:Result) {
  if (!result.ok && !i) {
    feedback(false,"Check the script","The result shows Lina’s diagnostic. Fix the marked line and check again, or open the hint.");
    return;
  }
  const expected = target(lesson,i).trim();
  const actual = output(result).trim();
  const inputs = lesson.cases[i].inputs as Resource[];
  const repeated = i > 0 && matches(lesson,result);
  const inline = repeated && inputs.length === 1 && inputs[0].text.length + actual.length + expected.length < 60;
  let details = "Compare your result with the goal. Check the fields, their types and the output format.";
  if (inline) {
    details = `When \`payload\` changes to \`${inputs[0].text}\`, the result should be \`${expected}\`. Your script still returns \`${actual}\`.`;
  } else if (repeated) {
    details = "The input changed, but your script returned the same answer. Check which fields you read from the input.";
  } else if (i) {
    details = "The first input passed. Open this check to see what changed.";
  } else if (expected.length+actual.length < 105 && actual !== expected) {
    details = `The goal is \`${expected}\`. Your script returned \`${actual}\`.`;
  }
  feedback(false,i ? `Check ${i+1} of ${lesson.cases.length} failed` : "Try one more change",details);
  const retry = byId<HTMLDetailsElement>("retry");
  retry.hidden = false;
  retry.open = repeated && !inline;
  byId("other-case").textContent = inputs.map(item=>item.name+"\n"+item.text).join("\n\n");
  byId("other-goal").textContent = target(lesson,i);
  byId("other-result").textContent = output(result);
}

async function evaluate(check:boolean) {
  clearTimeout(debounce);
  const id = ++ticket;
  const button = byId<HTMLButtonElement>("check");
  byId("response").hidden = true;
  button.disabled = check;
  status(check?"Checking…":"Running…");
  const first = await engine.evaluate(project);
  if (!first || id !== ticket) return;
  latest = first;
  display(check ? false : goal);
  program.mark(first.ok ? undefined : first.error);
  status(first.ok ? "Live" : "Error", first.ok?"ok":"error");
  if (!check) return;
  for (let i=0;i<lesson.cases.length;i++) {
    const run = i === 0 ? first : await engine.evaluate(projectFor(lesson,project.script,i));
    if (!run || id !== ticket) return;
    if (!matches(lesson,run,i)) {
      button.disabled = false;
      failure(i,run);
      return;
    }
  }
  button.disabled = false;
  completed.add(lesson.id);
  updateProgress();
  save();
  const done = completed.size === lessons.length;
  const last = index === lessons.length-1;
  byId("continue").querySelector("span")!.textContent = done ? "Open Studio" : last ? "First unfinished lesson" : "Next lesson";
  const count = lesson.cases.length;
  feedback(true, done ? "You finished the tutorial!" : `All ${count} checks passed`, lesson.why);
}

click("continue", () => {
  if (completed.size === lessons.length) byId("experiment").click();
  else go(index+1 < lessons.length ? index+1 : lessons.findIndex(l => !completed.has(l.id)));
});
click("contents", () => {
  const narrow = matchMedia("(max-width: 40rem)").matches;
  for (const chapter of directory.querySelectorAll("details")) {
    chapter.open = !narrow || !!chapter.querySelector("[aria-current]");
  }
  directory.showModal();
  directory.querySelector<HTMLElement>('[aria-current="step"]')?.scrollIntoView({block:"nearest"});
});
click("close-directory", () => directory.close());
directory.querySelectorAll("a").forEach(link => link.addEventListener("click", () => directory.close()));
click("prev", () => go(index-1));
click("next", () => go(index+1));
click("hint", () => toggleHint(Boolean(byId("hint-text").hidden)));
click("edit-script", () => { selectTab(0); program.focus(); });
click("result-tab", () => display(false));
click("goal-tab", () => display(true));
click("repeat", () => { display(false); void evaluate(false); });
click("check", () => { selectTab(0); void evaluate(true); });
click("restart", () => {
  selectTab(0);
  program.replace(lesson.starter);
  toast("Starter restored. Undo in the editor to go back.");
});
click("answer", () => solution.showModal());
for (const name of ["back","close-answer"]) click(name, () => solution.close());
click("apply", () => {
  solution.close();
  selectTab(0);
  program.replace(lesson.solution);
});
click("clear", () => erase.showModal());
click("cancel", () => erase.close());
click("confirm", () => {
  erase.close();
  directory.close();
  completed.clear();
  drafts.clear();
  history.replaceState(null,"","#"+lessons[0].id);
  show(0);
});
window.addEventListener("keydown", (event) => {
  if ((event.metaKey || event.ctrlKey) && event.key === "Enter" && !document.querySelector("dialog[open]")) {
    event.preventDefault();
    byId("check").click();
  }
});
function route(initial:boolean) {
  const found = lessonIndex(location.hash.slice(1));
  if (found < 0 && location.hash && location.hash !== "#main") toast("Lesson not found. Choose one from All lessons.");
  const which = found < 0 ? index : found;
  if (found < 0) history.replaceState(null,"","#"+lessons[which].id);
  if (initial || index !== which) show(which,!initial);
}
window.addEventListener("hashchange", () => route(false));
route(true);
