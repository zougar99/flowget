// The typed contract. These shapes are the ones the Rust side serialises
// (serde rename_all = "camelCase"), so a field added there without a field here
// is a TypeScript error on the first read, not a blank cell at runtime.

/** Every state a download can be in. `pendingApproval` has no automatic exit:
 *  it leaves only through an approve or a reject, which is the rule the whole
 *  browser integration depends on. */
export type Status =
  | "pendingApproval"
  | "queued"
  | "starting"
  | "downloading"
  | "paused"
  | "verifying"
  | "completed"
  | "failed"
  | "cancelled";

/** Where a download came from. The source decides the default policy:
 *  a browser capture lands in `pendingApproval`, a manual add may start. */
export type Source = "manual" | "chrome" | "firefox" | "watchFolder" | "scheduler" | "cli" | "api" | "recovery";

export interface Download {
  id: string;
  name: string;
  url: string;
  saveDir: string;
  size: number;
  downloaded: number;
  speed: number;
  status: Status;
  source: Source;
  category: string;
  queue: string | null;
  connections: number;
  addedAt: number;
  finishedAt: number | null;
  error: string | null;
  /** Bytes per second over the last ~60 samples, oldest first. */
  samples: number[];
}

export interface Category {
  id: string;
  name: string;
  saveDir: string;
  count: number;
}

export interface Settings {
  theme: "dark" | "light";
  accent: "flow" | "violet" | "cyan" | "emerald" | "amber" | "rose";
  density: "comfortable" | "compact";
  maxConnections: number;
  globalSpeedLimit: number;
  locale: "en" | "fr" | "darija" | "ar";
  autoStart: boolean;
  captureLinks: boolean;
  captureMedia: boolean;
  requireApproval: boolean;
}

export interface Stats {
  activeSpeed: number;
  activeCount: number;
  queuedCount: number;
  pendingCount: number;
  totalDownloaded: number;
  freeDisk: number;
}

export type View =
  | { kind: "dashboard" }
  | { kind: "all" }
  | { kind: "active" }
  | { kind: "pending" }
  | { kind: "queued" }
  | { kind: "completed" }
  | { kind: "failed" }
  | { kind: "paused" }
  | { kind: "history" }
  | { kind: "settings" };

export interface Bootstrap {
  downloads: Download[];
  categories: Category[];
  settings: Settings;
  stats: Stats;
  version: string;
  engine: { running: boolean; connections: number; host: string };
}

/** Events pushed by the backend. One channel, typed. */
export type CoreEvent =
  | { kind: "updated"; downloads: Download[] }
  | { kind: "stats"; stats: Stats }
  | { kind: "settings"; settings: Settings }
  | { kind: "toast"; level: "info" | "ok" | "warn" | "error"; message: string };
