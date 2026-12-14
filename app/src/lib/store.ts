// Application state: one object, one reducer-like setter. The store holds what
// the screen shows; the *rules* live in the backend, and nothing here decides
// whether a download may start.
import { createContext, useContext } from "react";
import type { Bootstrap, CoreEvent, Download, Settings, Stats, View } from "./types";
import { api, inTauri, onCoreEvent } from "./api";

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
    const unlisten = await onCoreEvent((e: CoreEvent) => {
      if (e.kind === "updated") set((s) => ({ ...s, downloads: e.downloads }));
      else if (e.kind === "stats") set((s) => ({ ...s, stats: e.stats }));
      else if (e.kind === "settings") set((s) => ({ ...s, settings: e.settings }));
      else if (e.kind === "toast")
        set((s) => ({ ...s, toasts: [...s.toasts, { id: toastId++, level: e.level, message: e.message }] }));
    });

    // Until the desktop shell emits CoreEvents, read its authoritative store
    // on a short interval. The backend ticker reconciles engine snapshots into
    // that store, so the installed app gets live progress without demo timers.
    let stopped = false;
    let refreshing = false;
    const refresh = async () => {
      if (refreshing || stopped) return;
      refreshing = true;
      try {
        const snapshot = await api.getDownloads();
        if (stopped) return;
        set((s) => {
          const previous = new Map(s.downloads.map((download) => [download.id, download]));
          const downloads = snapshot.map((download) => {
            const old = previous.get(download.id);
            const active = download.status === "starting" || download.status === "downloading" || download.status === "verifying";
            const advanced = !old || old.downloaded !== download.downloaded || old.speed !== download.speed;
            const samples = active
              ? advanced ? [...(old?.samples ?? download.samples), download.speed].slice(-40) : (old?.samples ?? download.samples)
              : download.samples;
            return { ...download, samples };
          });
          const sameRows = s.downloads.length === downloads.length && downloads.every((download, index) => {
            const old = s.downloads[index];
            return old.id === download.id && old.status === download.status && old.downloaded === download.downloaded &&
              old.size === download.size && old.speed === download.speed && old.name === download.name &&
              old.error === download.error && old.samples.length === download.samples.length;
          });
          if (sameRows) return s;

          const active = downloads.filter((d) => d.status === "starting" || d.status === "downloading" || d.status === "verifying");
          return {
            ...s,
            downloads,
            stats: s.stats ? {
              ...s.stats,
              activeSpeed: active.reduce((sum, d) => sum + d.speed, 0),
              activeCount: active.length,
              queuedCount: downloads.filter((d) => d.status === "queued").length,
              pendingCount: downloads.filter((d) => d.status === "pendingApproval").length,
              totalDownloaded: downloads.reduce((sum, d) => sum + d.downloaded, 0),
            } : s.stats,
          };
        });
      } catch {
        // A single missed poll is transient; command errors still surface from
        // the action that caused them instead of filling the toast stack.
      } finally {
        refreshing = false;
      }
    };
    let timer: number | undefined;
    if (inTauri) {
      timer = window.setInterval(() => void refresh(), 350);
    }
    return () => {
      stopped = true;
      if (timer !== undefined) window.clearInterval(timer);
      unlisten();
    };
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
