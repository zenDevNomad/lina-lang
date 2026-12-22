import catalogue from "../generated/functions.json";
import { pack } from "../lib/workspace.mjs";
import { token, startState } from "./language";
import { copy, toast } from "./feedback";

const get = (id: string) => document.getElementById(id)!;
const link = (id: string) => get(id) as HTMLAnchorElement;
const base = import.meta.env.BASE_URL.replace(/\/$/,"");
const root = document.querySelector<HTMLElement>(".reference")!;
const list = get("function-list");
const matches = get("matches");
const totals = matches.textContent;
const query = get("function-query") as HTMLInputElement;
const moduleSelect = get("module") as HTMLSelectElement;
const all = Array.from(list.querySelectorAll("a")).map((el,i) => {
  const fn = catalogue[i];
  return {el, fn, name:fn.name.toLowerCase(), text:`${fn.name} ${fn.module} ${fn.signature} ${fn.description}`.toLowerCase()};
});
type Item = typeof all[number];
let current: Item | undefined;
let hits: Item[] = [];
const initial = all.find(item=>item.fn.name==="map" && item.fn.module==="lina::Core")!;
const mobile = window.matchMedia("(max-width: 46rem)");

function inline(element: HTMLElement, text:string) {
  element.replaceChildren(...text.split("`").map((part,i)=>{
    if (i%2===0) return part;
    const code=document.createElement("code");
    code.textContent=part;
    return code;
  }));
}
function highlight(element: HTMLElement, code: string) {
  const stream = {string:code,pos:0};
  const state = startState();
  element.replaceChildren();
  while (stream.pos < code.length) {
    const from = stream.pos;
    const style = token(stream,state);
    const word = code.slice(from,stream.pos);
    if (!style || style === "variableName" || style === "operator") element.append(word);
    else {
      const span = document.createElement("span");
      span.className = "tok-"+style.replace(".","-");
      span.textContent = word;
      element.append(span);
    }
  }
}
function select(item:Item, open=false) {
  current?.el.removeAttribute("aria-current");
  current=item;
  item.el.setAttribute("aria-current","page");
  const {fn}=item;
  const moduleUrl=`${base}/reference/stdlib/${fn.page}/`;
  link("entry-module").textContent=fn.module;
  link("entry-module").href=moduleUrl;
  get("access").textContent=fn.constant ? "Constant" : fn.prelude ? "Available by default" : "Import this module";
  get("entry-name").textContent=fn.name;
  inline(get("entry-description"),fn.description);
  const signatures=fn.signature.split("\n");
  get("signature-title").textContent=signatures.length>1 ? "Signatures" : "Signature";
  const expand=get("show-overloads");
  expand.hidden=signatures.length<=3;
  function showSignatures(full=false) {
    highlight(get("signature"), (full?signatures:signatures.slice(0,3)).join("\n\n"));
    expand.textContent=full?"Show fewer signatures":`Show all ${signatures.length} signatures`;
    expand.setAttribute("aria-expanded",String(full));
    expand.onclick=()=>showSignatures(!full);
  }
  showSignatures();
  const project=fn.example;
  const inputs=[...project.inputs,...project.files];
  get("entry-inputs").replaceChildren(...inputs.map(file=>{
    const container=document.createElement("div");
    const label=document.createElement("strong");
    label.textContent=file.name+("mime" in file ? " · "+file.mime : "");
    const pre=document.createElement("pre");
    pre.tabIndex=0;
    pre.textContent=file.text;
    container.append(label,pre);
    return container;
  }));
  highlight(get("entry-script"),project.script);
  get("entry-result").hidden=fn.output==null;
  get("entry-output").textContent=fn.output??"";
  get("try-function").hidden=!!fn.cliOnly;
  get("use-cli").hidden=!fn.cliOnly;
  if (!fn.cliOnly) link("try-function").href=`${base}/playground/#${pack(project)}`;
  link("full-page").href=`${moduleUrl}#${fn.anchor}`;
  get("behavior").hidden=!fn.facts;
  if (fn.facts) {
    for(const [name,value] of Object.entries(fn.facts)) inline(get(name),value);
  }
  get("copy-function").onclick=()=>copy(item.el.href,"Reference link copied");
  get("copy-example").onclick=()=>copy(project.script,"Example copied");
  get("detail").scrollTop=0;
  if (open) {
    root.classList.add("selected");
    item.el.scrollIntoView({block:"nearest"});
    if (mobile.matches) window.scrollTo(0,0);
    if (document.activeElement!==document.body) get("entry-name").focus({preventScroll:true});
  }
}

function search(prefer?:Item) {
  const text=query.value.trim().toLowerCase();
  const words=text.split(/\s+/);
  const rank = ({name}:Item) => name === text ? 0 : name.startsWith(text)?1:name.includes(text)?2:3;
  hits=all.filter(item=>(!moduleSelect.value || item.fn.module===moduleSelect.value) &&
    words.every(word=>item.text.includes(word)));
  hits.sort((a,b)=>rank(a)-rank(b)||a.name.localeCompare(b.name,"en"));
  list.replaceChildren(...hits.map(item=>item.el));
  const filtered=!!(text||moduleSelect.value);
  matches.textContent=filtered ? (hits.length===1?"1 match":`${hits.length} matches`) : totals;
  get("clear").hidden=!filtered;
  get("entry").hidden=!hits.length;
  list.toggleAttribute("data-empty",!hits.length);
  get("no-entry").hidden=!!hits.length;
  list.scrollTop=0;
  if (!hits.length) return;
  const selected=prefer && hits.includes(prefer)?prefer:hits[0];
  select(selected);
  if (!mobile.matches && selected!==hits[0]) selected.el.scrollIntoView({block:"nearest"});
}

function browse() {
  let hash="";
  try { hash=decodeURIComponent(location.hash.slice(1)); } catch {}
  const selected=all.find(item=>`${item.fn.page}/${item.fn.name}`===hash);
  if (selected) {
    if (!hits.includes(selected)) {
      query.value=moduleSelect.value="";
      search(selected);
    }
    get("entry").hidden=false;
    select(selected,true);
  } else if (!location.hash && current && root.classList.contains("selected")) {
    showList();
  } else {
    if (location.hash) toast("This reference link is unknown. Showing map instead.");
    root.classList.remove("selected");
    query.value=moduleSelect.value="";
    search(initial);
  }
}
function filter() {
  root.classList.remove("selected");
  search();
  const hash=hits[0]&&!mobile.matches?hits[0].el.hash:"";
  history.replaceState(null,"",location.pathname+hash);
}
query.oninput=filter;
moduleSelect.onchange=filter;
get("clear").onclick=get("reset-search").onclick=()=>{
  query.value=moduleSelect.value="";
  filter();
  query.focus();
};
function showList() {
  root.classList.remove("selected");
  current?.el.focus();
}
get("go-back").onclick=()=>{
  history.replaceState(null,"",location.pathname);
  showList();
};
list.onclick=(event)=>{
  const anchor=(event.target as HTMLElement).closest("a");
  if (anchor && anchor.hash===location.hash && current) select(current,true);
};
document.addEventListener("keydown",event=>{
  if (event.key==="/" && event.target!==query && !event.metaKey && !event.ctrlKey && !event.altKey) {
    event.preventDefault();
    root.classList.remove("selected");
    query.focus();
    query.select();
  }
  if (event.target!==query && !list.contains(event.target as Node)) return;
  if (event.key==="Enter" && event.target===query && hits[0]) hits[0].el.click();
  if (event.key!=="ArrowDown" && event.key!=="ArrowUp") return;
  event.preventDefault();
  const pos=hits.findIndex(item=>item.el===event.target);
  const next=pos+(event.key==="ArrowDown"?1:-1);
  if (next<0) query.focus();
  else hits[next]?.el.focus();
});
window.addEventListener("hashchange",browse);
browse();
