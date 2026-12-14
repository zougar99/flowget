import { useCallback, useEffect, useMemo, useState } from "react";
import { StoreCtx, boot, initial, rowsFor, useStore, type AppState, type Setter } from "./lib/store";
import { api } from "./lib/api";
import { formatBytes, formatSpeed } from "./lib/format";
import { Sidebar } from "./views/Sidebar";
import { Dashboard } from "./views/Dashboard";
import { Pending } from "./views/Pending";
import { SettingsView } from "./views/Settings";
import { DownloadRow } from "./components/DownloadRow";
import { Icon } from "./components/Icons";
import { LogoMark } from "./components/Brand";
import { Toasts } from "./components/Toasts";
import { AddDownloadDialog } from "./components/AddDownloadDialog";
import { DownloadDetailsPanel } from "./components/DownloadDetailsPanel";

const TITLES: Record<string, { title: string; sub: string }> = {
  dashboard: { title: "Dashboard", sub: "what the engine is doing right now" },
  all: { title: "All downloads", sub: "everything this app has been asked to fetch" },
  active: { title: "Active", sub: "running, starting or being verified" },
  pending: { title: "Pending approval", sub: "captured, and waiting for a person" },
  queued: { title: "Queued", sub: "waiting for a free slot" },
  completed: { title: "Completed", sub: "fetched and verified" },
  failed: { title: "Failed", sub: "the server or the disk said no" },
  paused: { title: "Paused", sub: "stopped on purpose, resumable" },
  history: { title: "History", sub: "finished downloads, kept for the record" },
  settings: { title: "Settings", sub: "how the app behaves" },
};

function Shell() {
  const { state, set } = useStore();
  const rows = useMemo(() => rowsFor(state), [state]);
  const [theme, setTheme] = useState<"dark" | "light">("dark");
  const [addDialogOpen, setAddDialogOpen] = useState(false);
  const closeAddDialog = useCallback(() => setAddDialogOpen(false), []);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    if (state.settings) {
      document.documentElement.dataset.accent = state.settings.accent;
      document.documentElement.dataset.theme = state.settings.theme;
      setTheme(state.settings.theme);
    }
  }, [state.settings]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (addDialogOpen) return;
      const target = e.target instanceof HTMLElement ? e.target : null;
      const typing = target?.isContentEditable || Boolean(target?.closest("input, textarea, select"));
      if (typing) return;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "f") {
        e.preventDefault();
        document.getElementById("search")?.focus();
      }
      if (mod && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setAddDialogOpen(true);
      }
      if (mod && e.key.toLowerCase() === "a" && state.view.kind !== "settings") {
        e.preventDefault();
        set((s) => ({ ...s, selected: rows.map((d) => d.id) }));
      }
      if (e.key === "Escape" && !addDialogOpen) set((s) => ({ ...s, selected: [], query: "" }));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [addDialogOpen, rows, set, state.view.kind]);

  if (!state.ready) {
    return (
      <div style={{ display: "grid", placeItems: "center", height: "100%", color: "var(--text-tertiary)" }}>
        <div style={{ display: "flex", alignItems: "center", gap: "var(--spacing-100)" }}>
          <LogoMark size={28} /> <span className="t-body-5">Starting the engine…</span>
        </div>
      </div>
    );
  }

  if (state.error) {
    return (
      <main className="startup-error" role="alert">
        <LogoMark size={40} />
        <h1 className="t-title-2">FlowGet could not start</h1>
        <p className="t-body-6">{state.error}</p>
        <button className="btn btn--primary t-button-sm" onClick={() => window.location.reload()}>Try again</button>
      </main>
    );
  }

  const meta = TITLES[state.view.kind] ?? { title: "FlowGet", sub: "" };
  const selected = state.selected;
  const selectedDownloads = state.downloads.filter((d) => selected.includes(d.id));
  const startable = selectedDownloads.filter((d) => d.status === "queued" || d.status === "paused" || d.status === "failed").map((d) => d.id);
  const pausable = selectedDownloads.filter((d) => d.status === "starting" || d.status === "downloading" || d.status === "verifying").map((d) => d.id);
  const stats = state.stats;
  const running = state.downloads.filter((d) => d.status === "downloading" || d.status === "starting" || d.status === "verifying");

  return (
    <div className="app">
      <header className="titlebar">
        <div className="brand">
          <LogoMark size={24} className="brand__tile" />
          <span className="brand__name t-title-3">
            FlowGet <span className="t-caption-5">by DeveloApp</span>
          </span>
        </div>
        <div className="titlebar__spacer" />
        <div className="search">
          <span className="search__icon">
            <Icon name="search" size={15} />
          </span>
          <input
            id="search"
            className="search__input t-body-6"
            type="search"
            placeholder="Search downloads"
            aria-label="Search downloads"
            aria-keyshortcuts="Control+F Meta+F"
            value={state.query}
            onChange={(e) => set((s) => ({ ...s, query: e.target.value }))}
          />
          <span className="search__kbd" aria-hidden="true">Ctrl F</span>
        </div>
        <button
          className="btn btn--icon"
          title={theme === "dark" ? "Light theme" : "Dark theme"}
          aria-label={theme === "dark" ? "Switch to the light theme" : "Switch to the dark theme"}
          onClick={() => {
            const next = theme === "dark" ? "light" : "dark";
            setTheme(next);
            if (state.settings) {
              void attemptRun(set, () => api.updateSettings({ ...state.settings!, theme: next }));
            }
          }}
        >
          <Icon name={theme === "dark" ? "sun" : "moon"} size={16} />
        </button>
        <button
          className="btn btn--primary t-button-sm"
          title="New download (Ctrl+N)"
          aria-keyshortcuts="Control+N Meta+N"
          onClick={() => setAddDialogOpen(true)}
        >
          <Icon name="download" size={15} /> Add URL
        </button>
      </header>

      <Sidebar />

      <main className="main">
        <div className="toolbar">
          <span className="toolbar__title t-title-1">{meta.title}</span>
          {state.view.kind !== "settings" ? (
            <span className="toolbar__sub t-caption-5">
              {rows.length} {rows.length === 1 ? "item" : "items"} — {meta.sub}
            </span>
          ) : (
            <span className="toolbar__sub t-caption-5">{meta.sub}</span>
          )}
          <div className="toolbar__spacer" />
          {state.view.kind !== "settings" && state.view.kind !== "dashboard" ? (
            selected.length > 0 ? (
              <>
                <span className="toolbar__sub t-caption-4">{selected.length} selected</span>
                {startable.length > 0 ? (
                  <button className="btn btn--tertiary t-button-sm" onClick={() => void attemptRun(set, () => api.start(startable))}>
                    <Icon name="play" size={14} /> Start {startable.length}
                  </button>
                ) : null}
                {pausable.length > 0 ? (
                  <button className="btn btn--tertiary t-button-sm" onClick={() => void attemptRun(set, () => api.pause(pausable))}>
                    <Icon name="pause" size={14} /> Pause {pausable.length}
                  </button>
                ) : null}
                <button className="btn btn--danger t-button-sm" onClick={() => void attemptRun(set, () => api.remove(selected, false))}>
                  <Icon name="trash" size={14} /> Remove
                </button>
              </>
            ) : (
              <button
                className="btn btn--tertiary t-button-sm"
                disabled={running.length === 0}
                onClick={() => void attemptRun(set, () => api.pause(running.map((d) => d.id)))}
              >
                <Icon name="pause" size={14} /> Pause all
              </button>
            )
          ) : null}
        </div>

        {state.view.kind === "dashboard" ? (
          <Dashboard onAdd={() => setAddDialogOpen(true)} />
        ) : state.view.kind === "pending" ? (
          <Pending />
        ) : state.view.kind === "settings" ? (
          <SettingsView />
        ) : (
          <div className="content">
            <div className="content__inner">
              {rows.length === 0 ? (
                <div className="empty">
                  <LogoMark size={64} className="empty__mark" />
                  <h2 className="t-title-2">Nothing here yet</h2>
                  <p className="t-body-6">Downloads you add, or captures the browser sends for approval, appear in this list.</p>
                </div>
              ) : (
                <div className="download-list" role="grid" aria-label={meta.title}>
                  <div className="list-head t-caption-3" role="row" aria-hidden="true">
                    <span />
                    <span>File and status</span>
                    <span>Activity</span>
                    <span>Transfer</span>
                    <span>Time left</span>
                  </div>
                  <div className="list" role="rowgroup">
                    {rows.map((d) => (
                      <DownloadRow key={d.id} d={d} />
                    ))}
                  </div>
                </div>
              )}
            </div>
          </div>
        )}
        {selectedDownloads.length === 1 && state.view.kind !== "settings" ? (
          <DownloadDetailsPanel download={selectedDownloads[0]} />
        ) : null}
      </main>

      <footer className="statusbar t-caption-4">
        <span className="statusbar__item">
          <span className={stats && stats.activeCount > 0 ? "dot dot--online" : "dot dot--off"} aria-hidden="true" />
          {stats && stats.activeCount > 0 ? "Engine running" : "Engine idle"}
        </span>
        <span className="statusbar__item">{formatSpeed(stats?.activeSpeed ?? 0)}</span>
        <span className="statusbar__item">{formatBytes(stats?.totalDownloaded ?? 0)} this session</span>
        <span className="statusbar__spacer" />
        {stats?.pendingCount ? <span className="statusbar__item">Needs approval: {stats.pendingCount}</span> : null}
        <span className="statusbar__item">{stats?.freeDisk ? `${formatBytes(stats.freeDisk)} free` : ""}</span>
        <span className="statusbar__item">FlowGet {state.version}</span>
      </footer>

      <Toasts />
      {addDialogOpen ? <AddDownloadDialog onClose={closeAddDialog} /> : null}
    </div>
  );
}

/** A command that fails is a toast, not a crash: the rule broken on purpose is
 *  information. Kept here so the toolbar can use it without a second import. */
async function attemptRun(set: Setter, run: () => Promise<unknown>): Promise<void> {
  try {
    await run();
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    set((s) => ({ ...s, toasts: [...s.toasts, { id: Date.now(), level: "error", message }] }));
  }
}

export function App() {
  const [state, setState] = useState<AppState>(initial);
  const set: Setter = (fn) => setState((s) => fn(s));

  useEffect(() => {
    let dispose: (() => void) | undefined;
    void boot(set).then((d) => {
      dispose = d;
    });
    return () => dispose?.();
  }, []);

  return (
    <StoreCtx.Provider value={{ state, set }}>
      <Shell />
    </StoreCtx.Provider>
  );
}
