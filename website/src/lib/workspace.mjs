// The same data model is used by the docs, tour, example library and editor.
// A fragment carries only data. It cannot change engine limits or load URLs.
export const defaults = ["payload", "vars", "attributes"];
export const json = "application/json";
export const maxBytes = 4 * 1024 * 1024;
export const limits = {
  maxSteps: 5_000_000,
  maxStringBytes: maxBytes,
  maxCollectionLen: 200_000,
  maxOutputBytes: 2 * 1024 * 1024,
  maxMemoryBytes: 64 * 1024 * 1024,
};

export function data(name, value, mime = json) {
  return { name, text: typeof value === "string" ? value : JSON.stringify(value, null, 2), mime };
}

export function workspace(script, inputs = [], files = [], name = "main.lina") {
  return { name, script, inputs, files };
}

export function toBase64(bytes) {
  let text = "";
  for (let i = 0; i < bytes.length; i += 8192) text += String.fromCharCode(...bytes.subarray(i, i + 8192));
  return btoa(text);
}

export function fromBase64(encoded) {
  return Uint8Array.from(atob(encoded), (ch) => ch.charCodeAt(0));
}

export function pack(project) {
  const serialized = new TextEncoder().encode(JSON.stringify(project));
  if (serialized.length > maxBytes) throw new Error("This project is over 4 MiB. Use a smaller input or run it with the CLI.");
  return "workspace=" + toBase64(serialized).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

export const validName = (name) => typeof name === "string" && /^[A-Za-z_]\w{0,79}$/.test(name);
export function validFile(name) {
  return typeof name === "string" && name.length <= 200 &&
    name.split("/").every((part) => /^[\w.-]+$/.test(part) && ![".", ".."].includes(part));
}

export function validate(project) {
  const fail = () => { throw new Error("This Lina project is incomplete or invalid. Check the link or choose an example."); };
  if (!project || typeof project.script !== "string" || !validFile(project.name)) fail();
  let length = project.script.length;
  const list = (items, file) => {
    if (!Array.isArray(items) || items.length > 64) fail();
    const seen = new Set(file ? [project.name] : []);
    return items.map((item) => {
      if (!item || !(file ? validFile(item.name) : validName(item.name)) || seen.has(item.name)) fail();
      seen.add(item.name);
      if (typeof item.text !== "string") fail();
      length += item.text.length;
      const clean = { name: item.name, text: item.text };
      if (item.binary === true) clean.binary = true;
      if (!file) {
        if (typeof item.mime !== "string" || !item.mime || item.mime.length > 512 || /[\r\n]/.test(item.mime)) fail();
        clean.mime = item.mime;
      }
      return clean;
    });
  };
  const clean = workspace(project.script, list(project.inputs, false), list(project.files, true), project.name);
  if (length > maxBytes) throw new Error("Projects over 4 MiB need the CLI.");
  return clean;
}

export function unpack(value) {
  if (!value || value.length > Math.ceil(maxBytes * 4 / 3)) throw new Error("The shared project is missing or too large.");
  try {
    const bytes = fromBase64(value.replaceAll("-", "+").replaceAll("_", "/"));
    return validate(JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)));
  } catch {
    throw new Error("This link does not contain a complete Lina project. Try copying it again.");
  }
}

export function run(lina, project) {
  const encode = ({ name, text, mime, binary }) => binary ? { name, base64: text, mime } : { name, text, mime };
  const inputs = project.inputs.filter((item) => item.text !== "" || item.mime === "text/plain").map(encode);
  return lina.run(project.script, inputs, { name: project.name, files: project.files.map(encode), ...limits });
}
