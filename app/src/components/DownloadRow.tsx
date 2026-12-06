import { api } from "../lib/api";
import { formatBytes, formatEta, formatSpeed, percent } from "../lib/format";
import { attempt, useStore } from "../lib/store";
import type { Download } from "../lib/types";
import { Icon, type IconName } from "./Icons";
import { Sparkline } from "./Sparkline";

const CATEGORY_ICON: Record<string, IconName> = {
  video: "film",
  audio: "music",
  docs: "doc",
  apps: "app",
  archives: "box",
};

function statusLabel(d: Download): { text: string; cls: string } {
  switch (d.status) {
    case "pendingApproval":
      return { text: "Needs approval", cls: "badge--wait" };
    case "queued":
      return { text: "Queued", cls: "" };
    case "starting":
      return { text: "Starting", cls: "badge--active" };
    case "downloading":
      return { text: "Downloading", cls: "badge--active" };
    case "paused":
      return { text: "Paused", cls: "" };
    case "verifying":
      return { text: "Verifying", cls: "badge--active" };
    case "completed":
      return { text: "Completed", cls: "badge--ok" };
    case "failed":
      return { text: "Failed", cls: "badge--fail" };
    case "cancelled":
      return { text: "Cancelled", cls: "" };
  }
}

function barClass(d: Download): string {
  if (d.status === "completed") return "progress__bar progress__bar--done";
  if (d.status === "failed" || d.status === "cancelled") return "progress__bar progress__bar--fail";
  if (d.status === "pendingApproval") return "progress__bar progress__bar--wait";
  return "progress__bar";
}

export function DownloadRow({ d }: { d: Download }) {
  const { state, set } = useStore();
  const selected = state.selected.includes(d.id);
  const pct = d.status === "pendingApproval" ? 0 : percent(d.downloaded, d.size);
  const label = statusLabel(d);
  const left = Math.max(0, d.size - d.downloaded);
  const running = d.status === "downloading" || d.status === "starting" || d.status === "verifying";

  const toggle = () =>
    set((s) => ({
      ...s,
      selected: selected ? s.selected.filter((x) => x !== d.id) : [...s.selected, d.id],
    }));

  return (
    <div className="rowwrap">
      <div
        className="row"
        role="row"
        tabIndex={0}
        aria-selected={selected}
        onClick={toggle}
        onKeyDown={(e) => {
          if (e.key === " " || e.key === "Enter") {
            e.preventDefault();
            toggle();
          }
        }}
        style={selected ? { borderColor: "var(--accent)", background: "var(--accent-soft)" } : undefined}
      >
        <div className="row__icon" aria-hidden="true">
          <Icon name={CATEGORY_ICON[d.category] ?? "download"} size={17} />
        </div>
        <div style={{ minWidth: 0 }}>
          <div className="row__name" title={d.name}>
            {d.name}
          </div>
          <div className="row__meta">
            <span className={`badge ${label.cls}`}>{label.text}</span>
            <span>{d.source === "manual" ? "Manual" : d.source}</span>
            <span>{d.connections} conn</span>
            {d.error ? (
              <span style={{ color: "var(--danger)" }} title={d.error}>
                {d.error.slice(0, 60)}
              </span>
            ) : null}
          </div>
          <div className="progress" style={{ marginTop: 6 }}>
            <div className={barClass(d)} style={{ width: `${Math.max(pct, d.status === "pendingApproval" ? 100 : 2)}%` }} />
          </div>
        </div>
        <div>
          {running && d.samples.length > 2 ? <Sparkline data={d.samples} /> : <span className="row__num">—</span>}
        </div>
        <div className="row__num">
          {formatSpeed(d.speed)}
          <div style={{ fontSize: "var(--text-2xs)", color: "var(--text-tertiary)" }}>
            {formatBytes(d.downloaded)} / {formatBytes(d.size)}
          </div>
        </div>
        <div className="row__num row__num--eta">
          {running ? formatEta(left, d.speed) : "—"}
          <div className="row__actions" onClick={(e) => e.stopPropagation()}>
            {d.status === "pendingApproval" ? (
              <>
                <button className="iconbtn" title="Approve" onClick={() => void attempt(set, () => api.approve([d.id]))}>
                  <Icon name="approve" />
                </button>
                <button className="iconbtn" title="Reject" onClick={() => void attempt(set, () => api.reject([d.id]))}>
                  <Icon name="reject" />
                </button>
              </>
            ) : running ? (
              <button className="iconbtn" title="Pause" onClick={() => void attempt(set, () => api.pause([d.id]))}>
                <Icon name="pause" />
              </button>
            ) : d.status === "paused" || d.status === "queued" ? (
              <button className="iconbtn" title="Resume" onClick={() => void attempt(set, () => api.resume([d.id]))}>
                <Icon name="play" />
              </button>
            ) : d.status === "failed" ? (
              <button className="iconbtn" title="Retry" onClick={() => void attempt(set, () => api.retry([d.id]))}>
                <Icon name="retry" />
              </button>
            ) : null}
            <button className="iconbtn" title="Show in folder" onClick={() => void attempt(set, () => api.revealPath(d.saveDir))}>
              <Icon name="folder" />
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
