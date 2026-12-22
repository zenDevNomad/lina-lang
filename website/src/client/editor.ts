import { EditorState, Compartment, type Extension } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, hoverTooltip,
  highlightSpecialChars, drawSelection } from "@codemirror/view";
import { history, historyKeymap, defaultKeymap } from "@codemirror/commands";
import { StreamLanguage, HighlightStyle, bracketMatching, indentOnInput, foldGutter, foldKeymap, syntaxHighlighting } from "@codemirror/language";
import { completionKeymap, closeBrackets, closeBracketsKeymap, autocompletion, type CompletionContext } from "@codemirror/autocomplete";
import { search, searchKeymap, highlightSelectionMatches } from "@codemirror/search";
import { setDiagnostics } from "@codemirror/lint";
import { json } from "@codemirror/lang-json";
import { xml } from "@codemirror/lang-xml";
import { yaml } from "@codemirror/lang-yaml";
import { tags } from "@lezer/highlight";
import { token, startState, keywords, types } from "./language";
import functions from "../generated/functions.json";
import type { Problem } from "./engine";

const scriptLanguage = StreamLanguage.define({
  name: "lina", startState, token,
  languageData: { commentTokens:{line:"//",block:{open:"/*",close:"*/"}} },
});

const completions = functions.filter((entry) => entry.prelude && /^\w/.test(entry.name)).map(entry => ({
  label: entry.name, type: entry.constant ? "constant" : "function",
  detail: entry.module.split("::").pop(), info: entry.signature + "\n\n" + entry.description.replaceAll("`",""),
}));
const options = [
  ...["payload","vars","attributes"].map(label => ({label, type:"variable", boost: 12})),
  ...Array.from(keywords, label => ({label, type:"keyword"})),
  ...Array.from(types, label => ({label, type:"type"})),
  ...completions,
];
const source = (context: CompletionContext) => {
  const part = context.matchBefore(/[a-zA-Z_]\w*$/);
  if (!context.explicit && (!part || part.from > 0 && context.state.sliceDoc(part.from-1,part.from)===".")) return null;
  return { from: part?.from ?? context.pos, options, validFor: /^\w*$/ };
};

const colors = HighlightStyle.define([
  {tag:[tags.keyword,tags.operatorKeyword,tags.bool,tags.null,tags.atom],color:"var(--token-keyword)",fontWeight:"600"},
  {tag:[tags.function(tags.variableName),tags.function(tags.propertyName)],color:"var(--token-function)",fontWeight:"600"},
  {tag:[tags.special(tags.variableName),tags.typeName,tags.tagName],color:"var(--link)",fontWeight:"600"},
  {tag:[tags.propertyName,tags.attributeName],color:"var(--token-field)"},
  {tag:[tags.string,tags.attributeValue,tags.regexp],color:"var(--token-string)"},
  {tag:[tags.number,tags.literal],color:"var(--token-number)"},
  {tag:tags.comment,color:"var(--dim)",fontStyle:"italic"},
  {tag:[tags.operator,tags.bracket],color:"var(--body)"},
]);

const help = hoverTooltip((view,pos) => {
  const range = view.state.wordAt(pos);
  if (!range) return null;
  const name = view.state.sliceDoc(range.from,range.to);
  const fn = functions.find(item => item.name === name);
  if (!fn) return null;
  return {pos:range.from, end:range.to, above:true, create(){
    const dom=document.createElement("div");
    dom.className="function-help";
    const signature=document.createElement("code");
    signature.textContent=fn.signature.split("\n")[0];
    const link=document.createElement("a");
    link.href=import.meta.env.BASE_URL.replace(/\/$/,"") + `/reference/#${fn.page}/${encodeURIComponent(name)}`;
    link.target="_blank";
    link.rel="noopener";
    link.textContent=`Open ${fn.module}.${name} in the reference ↗`;
    dom.append(signature,document.createTextNode(fn.description.replaceAll("`","")),link);
    return { dom };
  }};
},{hoverTime:480});

function language(mime: string): Extension {
  if (mime === "lina") return [scriptLanguage, help, autocompletion({override:[source],activateOnTyping:true,icons:false})];
  if (/\/json\b|\+json\b/.test(mime)) return json();
  if (/\/xml\b|\+xml\b/.test(mime)) return xml();
  if (mime.includes("yaml")) return yaml();
  return [];
}

interface Settings {
  parent: HTMLElement;
  label: string;
  readOnly?: boolean;
  onEdit?: (text:string) => void;
  onCursor?: (line:number, column:number) => void;
}

// Keep a separate history for each open document, including the input tabs.
export class Editor {
  private view: EditorView;
  private wrap = new Compartment();
  private syntax = new Compartment();
  private histories = new Map<string, EditorState>();
  private key = "";
  private wrapped = true;
  private settings: Settings;

  constructor(settings: Settings) {
    this.settings = settings;
    this.view = new EditorView({ parent:settings.parent, state:this.create("", "") });
  }
  private create(doc: string, mime: string) {
    const { label, readOnly, onEdit, onCursor } = this.settings;
    const lineBreak = doc.includes("\r\n") ? "\r\n" : "\n";
    return EditorState.create({doc,extensions:[
      lineNumbers(), highlightSpecialChars(), drawSelection(),
      this.wrap.of(this.wrapped ? EditorView.lineWrapping : []),
      this.syntax.of(language(mime)), syntaxHighlighting(colors),
      EditorView.contentAttributes.of({ "aria-label":label, "aria-multiline":"true", role:"textbox",
        autocapitalize:"off", spellcheck:"false", ...(readOnly ? {"aria-readonly":"true",tabindex:"0"} : {}) }),
      search({top:true}), highlightSelectionMatches(),
      readOnly ? [EditorState.readOnly.of(true),EditorView.editable.of(false)] :
        [history(),closeBrackets(),bracketMatching(),indentOnInput(),highlightActiveLine(), highlightActiveLineGutter()],
      mime.includes("json") || mime.includes("xml") || mime.includes("yaml") ? foldGutter() : [],
      keymap.of([...closeBracketsKeymap,...completionKeymap,...defaultKeymap,...searchKeymap,...historyKeymap,...foldKeymap]),
      EditorView.updateListener.of((change) => {
        if (change.docChanged) onEdit?.(change.state.doc.sliceString(0,change.state.doc.length,lineBreak));
        if (change.selectionSet && onCursor) {
          const pos = change.state.selection.main.head;
          const line = change.state.doc.lineAt(pos);
          onCursor(line.number, pos - line.from + 1);
        }
      }),
    ]});
  }
  show(key: string, text: string, mime = "", label?: string) {
    if (this.key && !this.settings.readOnly) this.histories.set(this.key, this.view.state);
    this.key = key;
    if (label) this.settings.label = label;
    const state = this.histories.get(key);
    this.view.setState(state && state.doc.toString() === text.replaceAll("\r\n","\n") ? state : this.create(text,mime));
    this.setWrap(this.wrapped);
    const pos = this.view.state.selection.main.head;
    const line = this.view.state.doc.lineAt(pos);
    this.settings.onCursor?.(line.number, pos - line.from + 1);
  }
  replace(text: string) {
    this.view.dispatch({ changes: { from: 0, to: this.view.state.doc.length, insert: text }, selection: {anchor:0} });
    this.view.focus();
  }
  setWrap(wrap: boolean) {
    this.wrapped = wrap;
    this.view.dispatch({effects:this.wrap.reconfigure(wrap ? EditorView.lineWrapping : [])});
  }
  clearHistory() {
    this.key = "";
    this.histories.clear();
  }
  // Lina counts Unicode scalars, CodeMirror counts UTF-16 code units.
  private position(line: number, column = 1) {
    const doc = this.view.state.doc;
    const row = doc.line(Math.min(Math.max(1,line),doc.lines));
    let offset = row.from;
    let remaining = column - 1;
    for (const char of row.text) {
      if (!(row.number === 1 && offset === 0 && char === "\uFEFF") && remaining-- <= 0) break;
      offset += char.length;
    }
    return offset;
  }
  mark(problem?: Problem) {
    const doc = this.view.state.doc;
    if (!problem?.line || problem.line > doc.lines) {
      this.view.dispatch(setDiagnostics(this.view.state, []));
      return;
    }
    const from = this.position(problem.line,problem.column);
    const to = problem.endLine ? Math.max(from,this.position(problem.endLine,problem.endColumn)) : from;
    this.view.dispatch(setDiagnostics(this.view.state,[{from,to,severity:"error",message:problem.message,source:problem.code}]));
  }
  jump(line: number, column = 1) {
    const pos = this.position(line,column);
    this.view.dispatch({selection:{anchor:pos},scrollIntoView:true});
    this.view.focus();
  }
  focus() { this.view.focus(); }
  measure() { this.view.requestMeasure(); }
}
