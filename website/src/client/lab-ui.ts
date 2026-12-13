import formats from "../generated/formats.json";
import { fromBase64 } from "../lib/workspace.mjs";
import { saveFile, toast } from "./feedback";
import type { Resource } from "./engine";

export function byId<T extends HTMLElement = HTMLElement>(id: string) {
  return document.getElementById(id) as T;
}
export function input(id: string) { return byId<HTMLInputElement>(id); }
export function dialog(id: string) { return byId<HTMLDialogElement>(id); }
export function click(id: string, handler: () => void) { byId(id).onclick = handler; }

export function format(mime?: string) {
  return formats.find(f => f.mimeType === mime?.split(";")[0]);
}
export function mimeFromName(name: string) {
  return formats.find(f => f.extensions.some(ext => name.toLowerCase().endsWith(ext)))?.mimeType;
}
export function size(text: string, binary?: boolean) {
  const count = binary ? Math.floor(text.replace(/=+$/,"").length * .75) : new TextEncoder().encode(text).length;
  return count < 1024 ? count+" B" : count < 1024*1024 ? (count/1024).toFixed(1)+" KiB" : (count/1048576).toFixed(1)+" MiB";
}

export function download(item: Resource) {
  try {
    const data = item.binary ? fromBase64(item.text) : item.text;
    saveFile(new Blob([data], {type:item.mime ?? "text/plain"}), item.name.split("/").pop()!);
  } catch { toast("Check the Base64 bytes before downloading."); }
}

export function pick(accept: string, callback: (file: File) => Promise<void>) {
  const picker = input("picker");
  picker.value = "";
  picker.accept = accept;
  picker.onchange = async () => {
    const file = picker.files?.[0];
    if (!file) return;
    try {
      if (file.size > 4 * 1024 * 1024) throw new Error("Choose a file under 4 MiB or use the CLI.");
      await callback(file);
    } catch (error) {
      toast(error instanceof SyntaxError ? "Choose an exported Lina project or a .lina script." : (error as Error).message);
    }
  };
  picker.click();
}
