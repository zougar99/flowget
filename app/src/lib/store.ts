// Application state: one object, one reducer-like setter. The store holds what
// the screen shows; the *rules* live in the backend, and nothing here decides
// whether a download may start.
import { createContext, useContext } from "react";
import type { Bootstrap, CoreEvent, Download, Settings, Stats, View } from "./types";
import { api, onCoreEvent } from "./api";

export interface Toast {
  id: number;
  level: "info" | "ok" | "warn" | "error";
  message: string;
}

export interface AppState {
  ready: boolean;
  downloads: Download[];
  categories: Bootstrap["categories"];
  settings: Settings | null;
  stats: Stats | null;
  version: string;
  view: View;
  selected: string[];
  query: string;
  toasts: Toast[];
  error: string | null;
}

export const initial: AppState = {
  ready: false,
  downloads: [],
  categories: [],
  settings: null,
  stats: null,
  version: "",
  view: { kind: "all" },
  selected: [],
  query: "",
  toasts: [],
  error: null,
};

export type Setter = (fn: (s: AppState) => AppState) => void;

let toastId = 1;

export async function boot(set: Setter): Promise<() => void> {
  try {
    const b = await api.bootstrap();
    set((s) => ({
      ...s,
      ready: true,
      downloads: b.downloads,
      categories: b.categories,
      settings: b.settings,
      stats: b.stats,
      version: b.version,
    }));
    return await onCoreEvent((e: CoreEvent) => {
      if (e.kind === "updated") set((s) => ({ ...s, downloads: e.downloads }));
      else if (e.kind === "stats") set((s) => ({ ...s, stats: e.stats }));
      else if (e.kind === "settings") set((s) => ({ ...s, settings: e.settings }));
      else if (e.kind === "toast")
        set((s) => ({ ...s, toasts: [...s.toasts, { id: toastId++, level: e.level, message: e.message }] }));
    });
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    set((s) => ({ ...s, ready: true, error: message }));
    return () => undefined;
  }
}

/** Run a command and show the backend's refusal as a toast: a rule broken on
 *  purpose is information, not a crash. */
export async function attempt(set: Setter, run: () => Promise<unknown>, failTitle?: string): Promise<boolean> {
  try {
    await run();
    return true;
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    set((s) => ({
      ...s,
      toasts: [...s.toasts, { id: toastId++, level: "error", message: failTitle ? `${failTitle}: ${message}` : message }],
    }));
    return false;
  }
}

export const StoreCtx = createContext<{ state: AppState; set: Setter } | null>(null);

export function useStore() {
  const ctx = useContext(StoreCtx);
  if (!ctx) throw new Error("useStore outside the provider");
  return ctx;
}

/** The rows a view shows: the filter is presentation, the statuses are the
 *  backend's. */
export function rowsFor(state: AppState): Download[] {
  const q = state.query.trim().toLowerCase();
  const match = (d: Download) => !q || d.name.toLowerCase().includes(q) || d.url.toLowerCase().includes(q);
  const byView = (d: Download): boolean => {
    switch (state.view.kind) {
      case "dashboard":
        return true;
      case "all":
        return d.status !== "cancelled";
      case "active":
        return d.status === "downloading" || d.status === "starting" || d.status === "verifying";
      case "pending":
        return d.status === "pendingApproval";
      case "queued":
        return d.status === "queued";
      case "completed":
      case "history":
        return d.status === "completed";
      case "failed":
        return d.status === "failed";
      case "paused":
        return d.status === "paused";
      case "settings":
        return false;
    }
  };
  return state.downloads.filter((d) => byView(d) && match(d));
}

export function counts(downloads: Download[]) {
  const c = {
    all: 0, active: 0, pending: 0, queued: 0, completed: 0, failed: 0, paused: 0,
  };
  for (const d of downloads) {
    if (d.status !== "cancelled") c.all++;
    if (d.status === "downloading" || d.status === "starting" || d.status === "verifying") c.active++;
    if (d.status === "pendingApproval") c.pending++;
    if (d.status === "queued") c.queued++;
    if (d.status === "completed") c.completed++;
    if (d.status === "failed") c.failed++;
    if (d.status === "paused") c.paused++;
  }
  return c;
}
