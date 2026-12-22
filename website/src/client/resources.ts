import formats from "../generated/formats.json";
import { defaults, json, toBase64, validName, validFile } from "../lib/workspace.mjs";
import { Editor } from "./editor";
import { byId, input, dialog, click, format, size, download, mimeFromName, pick } from "./lab-ui";
import { copy, toast } from "./feedback";
import type { Problem, Project, Resource } from "./engine";

const displayNames = ["Payload","Variables","Attributes"];
const label = (name:string) => displayNames[defaults.indexOf(name)] ?? name;

export function createResources(change: () => void) {
  let project: Project;
  let activeInput: Resource;
  let activeFile: Resource | undefined;
  let diagnostic: Problem | undefined;

  function sourceName(problem: Problem) {
    return problem.module?.replace(/^\.\//, "") ?? project.name;
  }

  function mark(problem?: Problem) {
    diagnostic = problem;
    script.mark(problem && sourceName(problem) === (activeFile?.name ?? project.name) ? problem : undefined);
  }
  const inputs = new Editor({
    parent:byId("input-editor"), label:"Payload",
    onEdit(text) {
      activeInput.text = text;
      byId("input-size").textContent = size(text,activeInput.binary);
      change();
    },
  });
  const script = new Editor({
    parent:byId("script-editor"), label:"Lina script",
    onEdit(text) {
      if (activeFile) activeFile.text = text;
      else project.script = text;
      change();
    },
    onCursor(line,col) { byId("cursor").textContent = `Ln ${line}, Col ${col}`; },
  });

  function tabs(id: string, names: string[], selected: string, activate:(name:string)=>void) {
    const strip = byId(id);
    strip.replaceChildren(...names.map(name => {
      const button = document.createElement("button");
      button.type="button";
      button.textContent=id==="input-tabs" ? label(name) : name;
      button.title=name;
      button.setAttribute("aria-pressed",String(name===selected));
      button.onclick = () => {
        if (name !== selected) {
          activate(name);
          strip.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus({preventScroll:true});
        }
      };
      return button;
    }));
    const current = strip.querySelector<HTMLButtonElement>('[aria-pressed="true"]')!;
    if (current.offsetLeft < strip.scrollLeft || current.offsetLeft+current.offsetWidth > strip.scrollLeft+strip.clientWidth)
      strip.scrollLeft = Math.max(0,current.offsetLeft-16);
  }

  function showInput(name: string) {
    activeInput = project.inputs.find(item=>item.name===name)!;
    tabs("input-tabs",project.inputs.map(item=>item.name),name,showInput);
    const {mime,text,binary} = activeInput;
    inputs.show(name,text,binary ? "" : mime,label(name)+" input");
    byId("input-name").textContent = name;
    byId("input-size").textContent = size(text,binary);
    byId("format").querySelector("span")!.textContent = (format(mime)?.name.toUpperCase() ?? mime) + (binary?" · Base64":"");
    byId("format").title = `Change format · ${mime}`;
  }

  function showFile(name:string) {
    activeFile=project.files.find(item=>item.name===name);
    tabs("file-tabs",[project.name,...project.files.map(item=>item.name)],name,showFile);
    const language = !activeFile || name.endsWith(".lina") ? "lina" : mimeFromName(name);
    script.show(name,activeFile?.text ?? project.script,activeFile?.binary ? "" : language,activeFile ? "Project file "+name : "Lina script");
    mark(diagnostic);
    byId("script-kind").textContent = activeFile?.binary ? "Base64" : language === "lina" ? "Lina" : format(language)?.name.toUpperCase() ?? "Text";
  }

  function open(next: Project) {
    project=next;
    diagnostic=undefined;
    inputs.clearHistory();
    script.clearHistory();
    const base=defaults.map(name=>project.inputs.find(item=>item.name===name) ?? {name,text:"",mime:json});
    project.inputs=[...base,...project.inputs.filter(item=>!defaults.includes(item.name))];
    showInput(project.inputs.find(item=>item.text)?.name ?? "payload");
    showFile(project.name);
  }

  const modal = dialog("resource-dialog");
  const nameInput = input("resource-name");
  const type = byId<HTMLSelectElement>("format-list");
  const custom = input("custom-mime");
  const binary = input("binary");
  function checkFormat() {
    byId("custom-field").hidden = type.value !== "custom";
    custom.required = type.value === "custom";
  }
  type.onchange=() => {
    checkFormat();
    binary.checked = !!format(type.value)?.binary && type.value !== "multipart/form-data";
  };
  nameInput.oninput=() => nameInput.setCustomValidity("");

  function configure(file:boolean, editing:boolean, imported?: Resource, focusFormat = false) {
    const item = file ? activeFile : activeInput;
    const main = file && editing && !item;
    const base = !file && editing && defaults.includes(activeInput.name);
    const items = file ? project.files : project.inputs;
    const adding = !editing;
    const title = file ? "file" : "input";
    if (adding && items.length >= 64) { toast("This project already has 64 "+title+"s."); return; }
    byId("resource-heading").textContent = editing ? (file?"File settings":label(activeInput.name)+" settings") : "Add "+(file?"a file":"an input");
    byId("resource-label").querySelector("span")!.textContent=file?"File path":"Input name";
    nameInput.value = editing ? item?.name ?? project.name : imported?.name ?? "";
    nameInput.readOnly=base;
    nameInput.placeholder = file ? "lib/prices.lina" : "customers";
    nameInput.setCustomValidity("");
    byId("resource-help").textContent = file
      ? main ? "This file is the script that runs. Additional files can be imported from the script." : "Use a relative path such as lib/prices.lina. Files are available to this project only."
      : base ? "This input is available as "+activeInput.name+". An empty data editor leaves the input out of the run."
        : "Use this name directly in your script. For example, an input named customers is available as customers.";
    byId("format-field").hidden = file;
    const mime = editing ? item?.mime ?? json : json;
    type.value = formats.some(row=>row.mimeType===mime) ? mime : "custom";
    custom.value = type.value === "custom" ? mime : "";
    checkFormat();
    byId("base64-field").hidden=main;
    binary.checked = !!(editing ? item?.binary : imported?.binary);
    byId("commit-resource").textContent = editing?"Apply":"Add";
    byId("delete-resource").hidden = !editing || main;
    byId("delete-resource").textContent = base ? "Clear input" : "Remove";
    click("delete-resource", () => {
      if (!item || !window.confirm(base?"Clear the current input?":`Remove ${item.name} from this project?`)) return;
      if (base) item.text="";
      else items.splice(items.indexOf(item),1);
      modal.close();
      if (file) { script.clearHistory(); showFile(project.name); }
      else { inputs.clearHistory(); showInput(base?item.name:"payload"); }
      change();
    });
    byId<HTMLFormElement>("resource-form").onsubmit=(event) => {
      event.preventDefault();
      const name=nameInput.value.trim();
      let problem="";
      if (!(file? validFile(name):validName(name))) problem=file?"Use letters, numbers, /, _, - and . in a relative path.":"Use a letter or underscore first, followed by letters, digits or underscores.";
      else if (main && !name.endsWith(".lina")) problem="The main file needs the .lina extension.";
      else if ((file && !main && name===project.name) || items.some(other=>other.name===name && (!editing || other!==item)))
        problem="This name is already in use.";
      if (problem) {
        nameInput.setCustomValidity(problem);
        nameInput.reportValidity();
        return;
      }
      if (main) {
        project.name=name;
      } else {
        const updated: Resource = editing ? item! : imported ?? {name,text:""};
        updated.name=name;
        updated.binary=binary.checked;
        if (!file) updated.mime=type.value==="custom"?custom.value.trim():type.value;
        if (adding) items.push(updated);
      }
      modal.close();
      if (file) { script.clearHistory(); showFile(name); script.focus(); }
      else { inputs.clearHistory(); showInput(name); inputs.focus(); }
      change();
    };
    modal.showModal();
    if (base || focusFormat) type.focus();
  }

  async function read(file: File): Promise<Resource> {
    const mime=mimeFromName(file.name) ?? file.type ?? "";
    const binary=/\.(desc|pb|protoset)$/i.test(file.name) || !!format(mime)?.binary || (!format(mime) && !mime.startsWith("text/") && !!mime);
    return {name:file.name,mime:mime || "text/plain", binary,
      text: binary ? toBase64(new Uint8Array(await file.arrayBuffer())) : await file.text()};
  }
  click("add-input",()=>configure(false,false));
  click("input-options",()=>configure(false,true));
  click("format",()=>configure(false,true,undefined,true));
  click("add-file",()=>configure(true,false));
  click("file-options",()=>configure(true,true));
  click("upload-input",()=>pick("",async file=>{
    const data=await read(file);
    Object.assign(activeInput,{...data,name:activeInput.name});
    inputs.clearHistory();
    showInput(activeInput.name);
    change();
  }));
  click("upload-file",()=>pick("", async file=>configure(true,false,await read(file))));
  click("copy-script",()=>copy(activeFile?.text ?? project.script,"File copied"));
  click("download-script",()=>download(activeFile ?? {name:project.name,text:project.script}));
  return { inputs,script,open,
    mark,
    jump(problem: Problem) {
      const file = sourceName(problem);
      if (file !== project.name && !project.files.some(item=>item.name === file)) {
        toast("The file with this error is no longer in the project.");
        return;
      }
      if (file !== (activeFile?.name ?? project.name)) showFile(file);
      script.jump(problem.line!,problem.column);
    }
  };
}
