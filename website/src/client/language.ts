// The reference and editor share token names. Only editable pages need CodeMirror.
import { lina } from "../../../playground/highlight.js";
import functions from "../generated/functions.json";

export const keywords = new Set(lina.keywords);
export const types = new Set(lina.typeKeywords);
const known = new Set(functions.map(entry => entry.name));
type Cursor = { string:string; pos:number };
type LexState = { comment:boolean };
export const startState = ():LexState => ({ comment:false });

// These sticky patterns begin at the cursor, even for long, single-line inputs.
const parts: [RegExp,string|null][] = [
  [/\s+/y,null],
  [/\/\/[^\n]*/y,"comment"],
  [/(?:%lina\s+\d+\.\d+|---)/y,"keyword"],
  [/(?:application|text|multipart)\/[\w.+-]+/y,"typeName"],
  [/(?:"(?:[^"\\]|\\.)*"?|'(?:[^'\\]|\\.)*'?|`(?:[^`\\]|\\.)*`?)/y,"string"],
  [/(?:\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\|[^|\n]*\|)/y,"number"],
  [/[a-zA-Z_$][\w$]*/y,"word"],
  [/[=><!~?:&|+\-*\/^%@.#]+/y,"operator"],
];
const after = /\s*(:{1,2}|\()/y;

export function token(stream:Cursor,state:LexState):string|null {
  const {string,pos} = stream;
  if (state.comment || string.startsWith("/*",pos)) {
    const end = string.indexOf("*/",state.comment ? pos : pos+2);
    state.comment = end === -1;
    stream.pos = end === -1 ? string.length : end+2;
    return "comment";
  }
  for (const [pattern,style] of parts) {
    pattern.lastIndex = pos;
    const match = pattern.exec(string);
    if (!match) continue;
    stream.pos = pattern.lastIndex;
    if (style !== "word") return style;
    const word = match[0];
    if (["true","false","null"].includes(word)) return "atom";
    if (keywords.has(word)) return "keyword";
    if (types.has(word)) return "typeName";
    after.lastIndex = stream.pos;
    const next = after.exec(string)?.[1];
    if (next === ":") return "propertyName";
    if (known.has(word) || next === "(") return "variableName.function";
    if (["payload","vars","attributes"].includes(word)) return "variableName.special";
    return "variableName";
  }
  stream.pos++;
  return null;
}
