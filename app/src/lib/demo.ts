// The demo backend: the same commands as `app/src-tauri/src/commands.rs`, in
// memory, with a simulator that moves bytes so the screens can be looked at
// before the shell exists. It is not a mock of the UI — it is a backend with a
// clock: the state machine it enforces is the real one (pendingApproval has no
// automatic exit), so a screen that works here works against Rust.
import type { Bootstrap, Category, CoreEvent, Download, Settings, Source, Stats, Status } from "./types";

type Emit = (e: CoreEvent) => void;

const MB = 1024 * 1024;
const now = () => Date.now();

const cat = (id: string, name: string, saveDir: string): Category => ({ id, name, saveDir, count: 0 });

function seed(): { downloads: Download[]; categories: Category[]; settings: Settings } {
  const home = "C:\\Users\\you\\Downloads";
  const categories = [
    cat("video", "Video", `${home}\\Video`),
    cat("audio", "Audio", `${home}\\Audio`),
    cat("docs", "Documents", `${home}\\Documents`),
    cat("apps", "Applications", `${home}\\Apps`),
    cat("archives", "Archives", `${home}\\Archives`),
  ];
  const mk = (
    id: string,
    name: string,
    size: number,
    status: Status,
    source: Source,
    downloaded: number,
    category: string,
    extra: Partial<Download> = {},
  ): Download => ({
    id,
    name,
    url: `https://example.com/${encodeURIComponent(name)}`,
    saveDir: categories.find((c) => c.id === category)?.saveDir ?? home,
    size,
    downloaded,
    speed: 0,
    status,
    source,
    category,
    queue: null,
    connections: 8,
    addedAt: now(),
    finishedAt: null,
    error: null,
    samples: [],
    ...extra,
  });

  const downloads: Download[] = [
    mk("d1", "Ubuntu 24.04.1 Desktop amd64.iso", 6.1 * 1024 * MB, "downloading", "manual", 2.4 * 1024 * MB, "apps", {
      samples: [4.1, 5.2, 6.8, 7.4, 7.9, 8.4, 8.8, 9.1, 9.4, 9.2, 9.6, 9.9].map((m) => m * MB),
    }),
    mk("d2", "Blender 4.3 — installer", 312 * MB, "verifying", "manual", 312 * MB, "apps"),
    mk("d3", "The Pragmatic Programmer.pdf", 18.4 * MB, "completed", "chrome", 18.4 * MB, "docs", {
      finishedAt: now() - 3600_000,
    }),
    mk("d4", "Lo-fi study session.mp4", 240 * MB, "pendingApproval", "chrome", 0, "video", { queue: "q1" }),
    mk("d5", "shader-pack-2024.zip", 1.2 * 1024 * MB, "queued", "watchFolder", 0, "archives"),
    mk("d6", "Lecture 07 — Networking.m4a", 96 * MB, "paused", "firefox", 41 * MB, "audio", {
      error: null,
    }),
    mk("d7", "backup-2026-12-01.tar.gz", 2.8 * 1024 * MB, "failed", "scheduler", 1.1 * 1024 * MB, "archives", {
      error: "HTTP 503 — the server closed the connection (retried 3 times)",
    }),
    mk("d8", "report-q4-final (1).docx", 4.2 * MB, "completed", "chrome", 4.2 * MB, "docs", {
      finishedAt: now() - 86_400_000,
    }),
    mk("d9", "Defcon talk — raw capture.webm", 890 * MB, "pendingApproval", "firefox", 0, "video"),
    mk("d10", "Node.js v22.11.0 x64.msi", 30.1 * MB, "completed", "manual", 30.1 * MB, "apps", {
      finishedAt: now() - 172_800_000,
    }),
    mk("d11", "fonts-pack.otf", 2.1 * MB, "cancelled", "chrome", 0.4 * MB, "archives"),
  ];

  const settings: Settings = {
    theme: "dark",
    accent: "violet",
    density: "comfortable",
    maxConnections: 8,
    globalSpeedLimit: 0,
    locale: "en",
    autoStart: true,
    captureLinks: true,
    captureMedia: true,
    requireApproval: true,
  };
  return { downloads, categories, settings };
}

export class DemoBackend {
  private downloads: Download[];
  private categories: Category[];
  private settings: Settings;
  private emit: Emit;

  constructor(emit: Emit) {
    const s = seed();
    this.downloads = s.downloads;
    this.categories = s.categories;
    this.settings = s.settings;
    this.emit = emit;
    setInterval(() => this.tick(), 500);
  }

  /** Bytes per active item per tick: a little different each time, so the
   *  sparkline is a real series and not a flat line. */
  private tick() {
    let changed = false;
    for (const d of this.downloads) {
      if (d.status === "downloading") {
        const target = (6 + Math.random() * 5) * MB;
        d.speed = d.speed === 0 ? target : d.speed * 0.7 + target * 0.3;
        d.downloaded = Math.min(d.size, d.downloaded + d.speed / 2);
        d.samples = [...d.samples, d.speed].slice(-40);
        if (d.downloaded >= d.size) {
          d.status = "verifying";
          d.speed = 0;
        }
        changed = true;
      } else if (d.status === "starting") {
        d.status = "downloading";
        changed = true;
      } else if (d.status === "verifying") {
        // A checksum takes a moment; then it is done.
        if (Math.random() < 0.35) {
          d.status = "completed";
          d.finishedAt = now();
          this.emit({ kind: "toast", level: "ok", message: `${d.name} — completed` });
        }
        changed = true;
      }
    }
    if (changed) this.push();
  }

  private push() {
    this.emit({ kind: "updated", downloads: this.downloads });
    this.emit({ kind: "stats", stats: this.stats() });
  }

  private stats(): Stats {
    const active = this.downloads.filter((d) => d.status === "downloading" || d.status === "starting");
    return {
      activeSpeed: active.reduce((a, d) => a + d.speed, 0),
      activeCount: active.length,
      queuedCount: this.downloads.filter((d) => d.status === "queued").length,
      pendingCount: this.downloads.filter((d) => d.status === "pendingApproval").length,
      totalDownloaded: this.downloads.filter((d) => d.status === "completed").reduce((a, d) => a + d.size, 0),
      freeDisk: 118 * 1024 * MB,
    };
  }

  private ids(list: string[]): Download[] {
    return this.downloads.filter((d) => list.includes(d.id));
  }

  async invoke(cmd: string, args?: Record<string, unknown>): Promise<unknown> {
    const a = (args ?? {}) as { ids?: string[]; patch?: Partial<Settings>; path?: string };
    const ids = a.ids ?? [];
    // A command name that the Rust side does not have is a bug in the UI, not
    // a silent no-op: say so.
    const known = [
      "bootstrap", "start_items", "pause_items", "resume_items", "cancel_items", "retry_items",
      "delete_items", "approve_items", "reject_items", "update_settings", "get_downloads", "add_download", "reveal_path",
    ];
    if (!known.includes(cmd)) throw new Error(`unknown command: ${cmd}`);

    switch (cmd) {
      case "bootstrap":
        return {
          downloads: this.downloads,
          categories: this.categories,
          settings: this.settings,
          stats: this.stats(),
          version: "0.8.0",
          engine: { running: true, connections: 8, host: "flowget-engine" },
        } satisfies Bootstrap;

      case "start_items":
        for (const d of this.ids(ids)) {
          // Only a user-started item may leave pendingApproval, and only with
          // its own command: start on a pending item is refused, not silently
          // upgraded.
          if (d.status === "pendingApproval") throw new Error(`${d.name} needs approval first`);
          if (d.status === "queued" || d.status === "paused" || d.status === "failed") d.status = "starting";
        }
        break;
      case "pause_items":
        for (const d of this.ids(ids)) if (d.status === "downloading" || d.status === "starting") d.status = "paused";
        break;
      case "resume_items":
        for (const d of this.ids(ids)) if (d.status === "paused" || d.status === "queued") d.status = "starting";
        break;
      case "cancel_items":
        for (const d of this.ids(ids)) if (d.status !== "completed") d.status = "cancelled";
        break;
      case "retry_items":
        for (const d of this.ids(ids)) if (d.status === "failed") d.status = "starting";
        break;
      case "delete_items":
        this.downloads = this.downloads.filter((d) => !ids.includes(d.id));
        break;
      case "approve_items":
        for (const d of this.ids(ids)) if (d.status === "pendingApproval") d.status = "queued";
        break;
      case "reject_items":
        for (const d of this.ids(ids)) if (d.status === "pendingApproval") d.status = "cancelled";
        break;
      case "update_settings":
        this.settings = { ...this.settings, ...(a.patch ?? {}) };
        this.emit({ kind: "settings", settings: this.settings });
        return this.settings;
      case "get_downloads":
        return this.downloads;
      case "add_download": {
        const input = args as { url?: string; source?: Source; name?: string };
        const url = input.url?.trim() ?? "";
        let parsed: URL;
        try {
          parsed = new URL(url);
        } catch {
          throw new Error("Enter a valid HTTP or HTTPS address");
        }
        if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
          throw new Error("Only HTTP and HTTPS addresses are supported");
        }
        const pathName = parsed.pathname.split("/").filter(Boolean).pop();
        let suggestedName = pathName ?? "download";
        try {
          suggestedName = decodeURIComponent(suggestedName);
        } catch {
          // Keep the literal segment if the URL contains malformed escapes.
        }
        const name = (input.name?.trim() || suggestedName).replace(/[\\/:*?\"<>|\u0000-\u001f]/g, "_") || "download";
        const added: Download = {
          id: `manual-${now()}-${Math.random().toString(36).slice(2, 8)}`,
          name,
          url: parsed.href,
          saveDir: this.categories[0]?.saveDir ?? "Downloads",
          size: 0,
          downloaded: 0,
          speed: 0,
          status: "queued",
          source: "manual",
          category: "other",
          queue: null,
          connections: this.settings.maxConnections,
          addedAt: now(),
          finishedAt: null,
          error: null,
          samples: [],
        };
        this.downloads = [added, ...this.downloads];
        this.push();
        return added;
      }
      case "reveal_path":
        // The browser has no filesystem: a toast is the honest answer here.
        this.emit({ kind: "toast", level: "info", message: `Would open ${a.path} in Explorer (desktop build only)` });
        return null;
    }
    this.push();
    return null;
  }

}
