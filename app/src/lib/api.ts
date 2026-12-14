// The bridge to the Rust side. Inside Tauri the calls go through `invoke`
// (commands.rs); in the browser — the preview, a design review — an in-memory
// backend answers the same commands with the same shapes, so every screen can
// be looked at before the shell exists. No screen knows which one it is on.
import type { Bootstrap, CoreEvent, Download, Settings } from "./types";
import type { DemoBackend } from "./demo";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

type Invoke = (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
type Listener = (e: CoreEvent) => void;

let invokeImpl: Invoke | null = null;
let demo: DemoBackend | null = null;
const listeners = new Set<Listener>();

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!invokeImpl) {
    if (inTauri) {
      const core = await import("@tauri-apps/api/core");
      invokeImpl = core.invoke as Invoke;
    } else {
      if (import.meta.env.PROD) {
        throw new Error("FlowGet backend unavailable: open the desktop application.");
      }
      const { DemoBackend } = await import("./demo");
      demo = new DemoBackend((e) => listeners.forEach((l) => l(e)));
      // `invoke` is a class method: taking it off the instance loses `this`, and
      // the first command then throws "reading 'downloads' of undefined".
      invokeImpl = demo.invoke.bind(demo) as Invoke;
    }
  }
  return (await invokeImpl(cmd, args)) as T;
}

export async function onCoreEvent(handler: Listener): Promise<() => void> {
  if (inTauri) {
    const { listen } = await import("@tauri-apps/api/event");
    const unlisten = await listen<CoreEvent>("core", (e: { payload: CoreEvent }) => handler(e.payload));
    return unlisten;
  }
  listeners.add(handler);
  return () => listeners.delete(handler);
}

export const api = {
  bootstrap: () => call<Bootstrap>("bootstrap"),
  start: (ids: string[]) => call<void>("start_items", { ids }),
  pause: (ids: string[]) => call<void>("pause_items", { ids }),
  resume: (ids: string[]) => call<void>("resume_items", { ids }),
  cancel: (ids: string[]) => call<void>("cancel_items", { ids }),
  retry: (ids: string[]) => call<void>("retry_items", { ids }),
  remove: (ids: string[], deleteFile: boolean) => call<void>("delete_items", { ids, deleteFile }),
  approve: (ids: string[]) => call<void>("approve_items", { ids }),
  reject: (ids: string[]) => call<void>("reject_items", { ids }),
  updateSettings: (patch: Settings) => call<Settings>("update_settings", { patch }),
  getDownloads: () => call<Download[]>("get_downloads"),
  addDownload: (url: string, name?: string) =>
    call<Download>("add_download", { url, source: "manual", ...(name ? { name } : {}) }),
  revealPath: (path: string) => call<void>("reveal_path", { path }),
};
