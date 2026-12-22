import { validate } from "../lib/workspace.mjs";
import { toast } from "./feedback";
import type { Project } from "./engine";

interface Draft {
  title: string;
  project: Project;
  example?: string;
  autoRun: boolean;
}

// One recovery slot per tab. Only the history entry that made the edit
// can resume it automatically. Following another link always opens that link.
const key = "lina.playground.draft";
let pending: (Draft & {id: string}) | undefined;
let timer: number | undefined;
let blocked = false;

function warn(event: BeforeUnloadEvent) {
  event.preventDefault();
}

export function readDraft() {
  try {
    const saved = JSON.parse(sessionStorage.getItem(key) ?? "null");
    if (!saved || typeof saved.id !== "string" || typeof saved.title !== "string") return;
    return {
      current: saved.id === history.state?.linaDraft,
      title: saved.title,
      example: saved.example,
      project: validate(saved.project) as Project,
      autoRun: saved.autoRun !== false,
    };
  } catch {
    // Invalid or unavailable storage must not block opening a project.
  }
}

function reset() {
  pending = undefined;
  clearTimeout(timer);
  window.removeEventListener("beforeunload", flushDraft);
  window.removeEventListener("beforeunload", warn);
  blocked = false;
}

export function forgetDraft() {
  reset();
  try { sessionStorage.removeItem(key); } catch { /* Storage is disabled. */ }
}

export function flushDraft(event?: BeforeUnloadEvent) {
  if (!pending) return;
  const draft = pending;
  try {
    validate(draft.project);
    sessionStorage.setItem(key, JSON.stringify(draft));
    reset();
  } catch {
    if (!blocked) {
      blocked = true;
      toast("This tab can’t keep a draft. Export your project before leaving.");
    }
    if (event) warn(event);
  }
}

// Save the first edit immediately. Coalesce typing, and flush before the
// tab goes into the background or the user reloads.
document.addEventListener("visibilitychange", () => { if (document.hidden) flushDraft(); });
window.addEventListener("pagehide", () => flushDraft());

export function rememberDraft(draft: Draft) {
  const first = !history.state?.linaDraft;
  const id = history.state?.linaDraft ?? Date.now().toString();
  if (first) {
    try { history.replaceState({linaDraft:id}, ""); }
    catch {
      if (!blocked) toast("Draft recovery is unavailable. Export your project before leaving.");
      blocked = true;
      window.addEventListener("beforeunload", warn);
      return;
    }
  }
  pending = { ...draft, id };
  window.addEventListener("beforeunload", flushDraft);
  clearTimeout(timer);
  if (first) flushDraft();
  else timer = window.setTimeout(flushDraft, 150);
}
