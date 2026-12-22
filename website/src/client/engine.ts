import { version } from "../../.playground/version.json";
import { validate } from "../lib/workspace.mjs";

declare global {
  interface Window {
    __linaOfflineWorker?: () => Worker;
  }
}

export interface Resource { name: string; text: string; mime?: string; binary?: boolean }
export interface Project { name: string; script: string; inputs: Resource[]; files: Resource[] }
export interface Problem { code: string; message: string; rendered: string; line?: number; column?: number; endLine?: number; endColumn?: number; module?: string | null }
interface Run { elapsed?: number; logs: string[]; warnings: string[] }
export type Result = Run & (
  | { ok: true; mime: string; output?: string; outputBase64?: string }
  | { ok: false; error: Problem }
);

function failure(message: string): Result {
  return { ok:false, logs:[], warnings:[], error:{ code:"Browser", message, rendered:message } };
}

// One worker per active page. A new edit replaces a queued job, and a stuck
// run can be stopped without losing the source or leaving stale output.
export class Engine {
  private worker?: Worker;
  private ready = false;
  private busy = false;
  private timer?: number;
  private pending?: { project: Project; finish: (result?: Result) => void };

  evaluate(project: Project): Promise<Result | undefined> {
    this.cancel();
    const offline = window.__linaOfflineWorker;
    if (!offline && version === "missing") return Promise.resolve(failure("Run cargo run -p xtask -- playground, then rebuild the website to enable the editor."));
    try {
      project = validate(project);
    } catch (error) {
      return Promise.resolve(failure((error as Error).message));
    }
    return new Promise((finish) => {
      this.pending = { project, finish };
      if (this.ready) return this.send();
      if (this.worker) return;
      try {
        const worker = offline ? offline() : new Worker(new URL("./engine.worker.ts", import.meta.url), { type: "module" });
        this.worker = worker;
        this.timer = window.setTimeout(() => this.stop("The engine took too long to start. Try running the script again."), 45000);
        worker.onmessage = ({ data }) => {
          if (worker !== this.worker) return;
          window.clearTimeout(this.timer);
          if (data.failure) return this.stop(data.failure);
          if (data.ready) {
            this.ready = true;
            return this.send();
          }
          this.busy = false;
          this.pending?.finish({ ...data.result, elapsed: data.elapsed });
          this.pending = undefined;
        };
        worker.onerror = () => {
          if (worker === this.worker) this.stop("Could not start the browser engine. Reload the page and try again.");
        };
        if (offline) {
          worker.postMessage({ gzip: document.getElementById("lina-wasm-b64")?.textContent?.trim() });
        } else {
          const root = import.meta.env.BASE_URL.replace(/\/$/, "");
          worker.postMessage({ url: `${root}/playground/lina.wasm?v=${version}` });
        }
      } catch {
        this.stop("This browser cannot start a web worker. Try a current browser or the CLI.");
      }
    });
  }

  private send() {
    if (!this.pending || !this.worker) return;
    this.busy = true;
    this.timer = window.setTimeout(() => this.stop("This run exceeded 5 seconds. Use a smaller input or run the script with the CLI."), 5000);
    this.worker.postMessage({ project: this.pending.project });
  }

  cancel() {
    if (this.busy) return this.stop();
    this.pending?.finish();
    this.pending = undefined;
  }

  stop(reason?: string) {
    window.clearTimeout(this.timer);
    this.worker?.terminate();
    this.worker = undefined;
    this.ready = this.busy = false;
    this.pending?.finish(reason ? failure(reason) : undefined);
    this.pending = undefined;
  }
}
