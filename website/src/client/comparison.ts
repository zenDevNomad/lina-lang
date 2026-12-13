import { diffLines } from "diff";
import type { Resource } from "./engine";
import { size } from "./lab-ui";

function describe(item: Resource) {
  return `${item.mime} · ${size(item.text,item.binary)}`;
}

// Compare the writer's actual text. Parsing and re-serializing JSON here
// would hide changes to ordering, number precision or repeated fields.
export function compare(before:Resource, after:Resource) {
  const box = document.createElement("div");
  const title = document.createElement("strong");
  const info = document.createElement("p");
  box.className = "comparison-summary";
  box.append(title,info);
  const same = before.text===after.text && !!before.binary===!!after.binary;
  if (same && before.mime===after.mime) {
    title.textContent = "Matches the pinned result";
    info.textContent = "Edit an input or the script. Your next result will be compared here.";
    return [box];
  }
  title.textContent = same ? "Only the format changed" : "The result changed";
  info.textContent = `Pinned ${describe(before)} · Now ${describe(after)}`;
  if (same) return [box];
  if (before.binary || after.binary) {
    info.textContent += ". Binary results are compared byte for byte.";
    return [box];
  }
  const lines = document.createElement("pre");
  const changes = before.text.length+after.text.length < 512000 &&
    diffLines(before.text,after.text,{timeout:75,maxEditLength:512});
  if (!changes) {
    info.textContent += ". This change is too large to show line by line.";
    return [box];
  }
  let added = 0, removed = 0;
  for (const change of changes) {
    const row = document.createElement(change.added?"ins":change.removed?"del":"span");
    const prefix = change.added ? "+ " : change.removed ? "− " : "  ";
    if (change.added) added += change.count;
    if (change.removed) removed += change.count;
    const text = change.value.replace(/\n$/,"").replaceAll("\r","␍");
    row.textContent = prefix+text.replaceAll("\n","\n"+prefix)+(change.value.endsWith("\n") || !change.added && !change.removed ? "" : "  ∎");
    lines.append(row);
  }
  title.textContent = `+${added} added    −${removed} removed`;
  return [box,lines];
}
