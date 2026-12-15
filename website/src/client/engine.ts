import { version } from "../../.playground/version.json";
import { run, validate } from "../lib/workspace.mjs";

type OfflineLoader = () => Promise<{ run: (script: string, inputs: unknown[], options: unknown) => unknown }>;
const offlineLoader = (): OfflineLoader | undefined =>
  (globalThis as unknown as { __linaOfflineLoad?: OfflineLoader }).__linaOfflineLoad;

export interface Resource { name: string; text: string; mime?: string; binary?: boolean }
export interface Project { name: string; script: string; inputs: Resource[]; files: Resource[] }
export interface Problem { code: string; message: string; rendered: string; line?: number; column?: number }
interface Run { elapsed: number; logs: string[]; warnings: string[] }
export type Result = Run & (
  | { ok: true; mime: string; output?: string; outputBase64?: string }
  | { ok: false; error: Problem }
);

function failure(message: string): Result {
  return { ok:false, logs:[], warnings:[], elapsed:0, error:{ code:"Browser", message, rendered:message } };
}

// One worker per active page. A new edit replaces a queued job, and a stuck
// run can be stopped without losing the source or leaving stale output.
export class Engine {
  private worker?: Worker;
  private ready = false;
  private busy = false;
  private timer?: number;
  private pending?: { project: Project; finish: (result?: Result) => void };
  private offlineEngine?: Promise<Awaited<ReturnType<OfflineLoader>>>;

  evaluate(project: Project): Promise<Result | undefined> {
    this.cancel();
    const loader = offlineLoader();
    if (!loader && version === "missing") return Promise.resolve(failure("Run cargo run -p xtask -- playground, then rebuild the website to enable the editor."));
    try {
      project = validate(project);
    } catch (error) {
      return Promise.resolve(failure((error as Error).message));
    }
    if (loader) {
      return new Promise((finish) => {
        this.pending = { project, finish };
        this.busy = true;
        this.offlineEngine ??= loader();
        this.offlineEngine.then(
          (eng) => {
            if (!this.pending || this.pending.project !== project) return;
            const start = performance.now();
            const res = run(eng, project) as Omit<Result, "elapsed">;
            this.busy = false;
            this.pending.finish({ ...res, elapsed: performance.now() - start } as Result);
            this.pending = undefined;
          },
          (err) => {
            this.busy = false;
            this.pending?.finish(failure(err instanceof Error ? err.message : String(err)));
            this.pending = undefined;
          }
        );
      });
    }
    return new Promise((finish) => {
      this.pending = { project, finish };
      if (this.ready) return this.send();
      if (this.worker) return;
      try {
        const worker = new Worker(new URL("./engine.worker.ts", import.meta.url), { type: "module" });
        this.worker = worker;
        this.timer = window.setTimeout(() => this.stop("The engine took too long to download. Check your connection and run again."), 45000);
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
        const root = import.meta.env.BASE_URL.replace(/\/$/, "");
        worker.postMessage({url: `${root}/playground/lina.wasm?v=${version}`});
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
