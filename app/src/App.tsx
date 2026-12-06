import { useEffect, useMemo, useState } from "react";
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

const TITLES: Record<string, string> = {
  dashboard: "Dashboard",
  all: "All downloads",
  active: "Active",
  pending: "Pending approval",
  queued: "Queued",
  completed: "Completed",
  failed: "Failed",
  paused: "Paused",
  history: "History",
  settings: "Settings",
};

function Shell() {
  const { state, set } = useStore();
  const rows = useMemo(() => rowsFor(state), [state]);
  const [theme, setTheme] = useState<"dark" | "light">("dark");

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
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "f") {
        e.preventDefault();
        document.getElementById("search")?.focus();
      }
      if (mod && e.key.toLowerCase() === "a" && state.view.kind !== "settings") {
        e.preventDefault();
        set((s) => ({ ...s, selected: rows.map((d) => d.id) }));
      }
      if (e.key === "Escape") set((s) => ({ ...s, selected: [], query: "" }));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [rows, set, state.view.kind]);

  if (!state.ready) {
    return (
      <div style={{ display: "grid", placeItems: "center", height: "100%", color: "var(--text-tertiary)" }}>
        <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
          <LogoMark size={26} /> <span>Starting the engine…</span>
        </div>
      </div>
    );
  }

  const title = TITLES[state.view.kind] ?? "FlowGet";
  const selected = state.selected;
  const stats = state.stats;

  return (
    <div className="app">
      <header className="titlebar">
        <div className="brand">
          <LogoMark size={22} className="brand__tile" />
          <span className="brand__name">
            FlowGet <span>by DeveloApp</span>
          </span>
        </div>
        <div className="titlebar__spacer" />
        <div style={{ position: "relative" }}>
          <input
            id="search"
            type="search"
            placeholder="Search downloads  (Ctrl+F)"
            value={state.query}
            onChange={(e) => set((s) => ({ ...s, query: e.target.value }))}
            style={{
              width: 260,
              height: 28,
              padding: "0 10px 0 30px",
              borderRadius: 8,
              border: "1px solid var(--border)",
              background: "var(--surface-raised)",
              outline: "none",
            }}
          />
          <span style={{ position: "absolute", left: 9, top: 6, color: "var(--text-tertiary)" }}>
            <Icon name="search" size={15} />
          </span>
        </div>
        <button className="iconbtn" title={theme === "dark" ? "Light theme" : "Dark theme"} onClick={() => {
          const next = theme === "dark" ? "light" : "dark";
          setTheme(next);
          void api.updateSettings({ theme: next });
        }}>
          <Icon name={theme === "dark" ? "sun" : "moon"} />
        </button>
        <button className="btn btn--primary" onClick={() => set((s) => ({ ...s, view: { kind: "all" }, toasts: [...s.toasts, { id: Date.now(), level: "info", message: "Add URL: the dialog lands with the shell (phase 5)." }] }))}>
          <Icon name="download" size={14} /> Add URL
        </button>
      </header>

      <Sidebar />

      <main className="main">
        {state.view.kind === "dashboard" ? (
          <Dashboard />
        ) : state.view.kind === "pending" ? (
          <Pending />
        ) : state.view.kind === "settings" ? (
          <SettingsView />
        ) : (
          <>
            <div className="toolbar">
              <span className="toolbar__title">{title}</span>
              <span className="toolbar__sub">{rows.length} items</span>
              <div className="toolbar__spacer" />
              {selected.length > 0 ? (
                <>
                  <span className="toolbar__sub">{selected.length} selected</span>
                  <button className="btn" onClick={() => void api.start(selected)}>
                    <Icon name="play" size={13} /> Start
                  </button>
                  <button className="btn" onClick={() => void api.pause(selected)}>
                    <Icon name="pause" size={13} /> Pause
                  </button>
                  <button className="btn btn--danger" onClick={() => void api.remove(selected, false)}>
                    <Icon name="trash" size={13} /> Remove
                  </button>
                </>
              ) : (
                <button className="btn btn--ghost" onClick={() => void api.pause(state.downloads.filter((d) => d.status === "downloading").map((d) => d.id))}>
                  <Icon name="pause" size={13} /> Pause all
                </button>
              )}
            </div>
            <div className="content">
              {rows.length === 0 ? (
                <div className="empty">
                  <LogoMark size={64} className="empty__mark" />
                  <h2>Nothing here yet</h2>
                  <p>Downloads you add, or captures the browser sends for approval, appear in this list.</p>
                </div>
              ) : (
                <div className="list" role="grid">
                  {rows.map((d) => (
                    <DownloadRow key={d.id} d={d} />
                  ))}
                </div>
              )}
            </div>
          </>
        )}
      </main>

      <footer className="statusbar">
        <span style={{ display: "inline-flex", alignItems: "center", gap: 7 }}>
          <span className="dot" /> Engine running
        </span>
        <span>{formatSpeed(stats?.activeSpeed ?? 0)}</span>
        <span>{formatBytes(stats?.totalDownloaded ?? 0)} downloaded</span>
        <span className="statusbar__spacer" />
        <span>{stats?.freeDisk ? `${formatBytes(stats.freeDisk)} free` : ""}</span>
        <span>FlowGet {state.version}</span>
      </footer>

      <Toasts />
    </div>
  );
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
