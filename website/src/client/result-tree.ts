// Render the parsed source directly. JSON.parse would round very large numbers
// and silently collapse repeated keys, both of which Lina preserves.
import { parser } from "@lezer/json";
import type { SyntaxNode } from "@lezer/common";

export function renderTree(host: HTMLElement, text: string) {
  function row(node: SyntaxNode, title: string, depth: number): HTMLElement {
    const branch = node.name === "Object" || node.name === "Array";
    const line = document.createElement(branch ? "details" : "div");
    const header = document.createElement(branch ? "summary" : "span");
    if (title) {
      const field = document.createElement("b");
      field.textContent = title;
      header.append(field, "  ");
    }
    line.append(header);
    if (!branch) {
      const literal = document.createElement("span");
      literal.className = node.name === "String" ? "string" : "literal";
      literal.textContent = text.slice(node.from, node.to);
      header.append(literal);
      return line;
    }
    const items: {name: string; value: SyntaxNode}[] = [];
    for (let child=node.firstChild; child; child=child.nextSibling) {
      if (/^[\[\]\{\},]$/.test(child.name)) continue;
      if (child.name === "Property" && child.firstChild && child.lastChild) {
        const key = text.slice(child.firstChild.from,child.firstChild.to);
        items.push({name:key, value:child.lastChild});
      } else {
        items.push({name:`[${items.length}]`, value:child});
      }
    }
    const count = document.createElement("span");
    count.className = "tree-count";
    count.textContent = node.name === "Object" ? `{ ${items.length} }` : `[ ${items.length} ]`;
    header.append(count);
    let shown = 0;
    function populate() {
      const end = Math.min(shown+100, items.length);
      while (shown < end) {
        const item = items[shown++];
        line.append(row(item.value,item.name,depth+1));
      }
      if (shown < items.length) {
        const more = document.createElement("button");
        more.className = "inline-link";
        more.textContent = "Show more";
        more.onclick = () => { more.remove(); populate(); };
        line.append(more);
      }
    }
    const details = line as HTMLDetailsElement;
    if (depth < 1 || (depth === 1 && items.length <= 6)) {
      populate();
      details.open = true;
    } else {
      details.addEventListener("toggle", () => { if (details.open && !shown) populate(); }, { once:true });
    }
    return line;
  }
  const doc = parser.parse(text);
  host.replaceChildren();
  if (doc.topNode.firstChild) host.append(row(doc.topNode.firstChild, "", 0));
}
