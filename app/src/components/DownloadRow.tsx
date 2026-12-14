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

const SOURCE_LABEL: Record<string, string> = {
  manual: "Added by hand",
  chrome: "Chrome",
  firefox: "Firefox",
  watchFolder: "Watch folder",
  scheduler: "Scheduler",
  cli: "Command line",
  api: "Local API",
  recovery: "Resumed after a restart",
};

/** Status is a colour *and* a word: colour alone is never the signal. */
function status(d: Download): { text: string; tone: string; dot: string } {
  switch (d.status) {
    case "pendingApproval":
      return { text: "Needs approval", tone: "badge--wait", dot: "" };
    case "queued":
      return { text: "Queued", tone: "", dot: "" };
    case "starting":
      return { text: "Starting", tone: "badge--active", dot: "" };
    case "downloading":
      return { text: "Downloading", tone: "badge--active", dot: "" };
    case "paused":
      return { text: "Paused", tone: "", dot: "" };
    case "verifying":
      return { text: "Verifying", tone: "badge--active", dot: "" };
    case "completed":
      return { text: "Completed", tone: "badge--ok", dot: "badge__dot" };
    case "failed":
      return { text: "Failed", tone: "badge--fail", dot: "" };
    case "cancelled":
      return { text: "Cancelled", tone: "", dot: "" };
  }
}

function bar(d: Download): string {
  if (d.status === "completed") return "progress__bar progress__bar--done";
  if (d.status === "failed" || d.status === "cancelled") return "progress__bar progress__bar--fail";
  if (d.status === "pendingApproval") return "progress__bar progress__bar--wait";
  if (d.status === "paused" || d.status === "queued") return "progress__bar progress__bar--idle";
  return "progress__bar";
}

export function DownloadRow({ d }: { d: Download }) {
  const { state, set } = useStore();
  const selected = state.selected.includes(d.id);
  const pct = d.status === "pendingApproval" ? 0 : percent(d.downloaded, d.size);
  const info = status(d);
  const left = Math.max(0, d.size - d.downloaded);
  const running = d.status === "downloading" || d.status === "starting" || d.status === "verifying";

  const toggle = () =>
    set((s) => ({
      ...s,
      selected: selected ? s.selected.filter((x) => x !== d.id) : [...s.selected, d.id],
    }));

  return (
    <div
      className="row"
      role="row"
      tabIndex={0}
      aria-selected={selected}
      aria-label={`${d.name}, ${info.text}`}
      onClick={toggle}
      onKeyDown={(e) => {
        if (e.key === " " || e.key === "Enter") {
          e.preventDefault();
          toggle();
        }
      }}
    >
      <div className="row__icon" aria-hidden="true">
        <Icon name={CATEGORY_ICON[d.category] ?? "download"} size={18} />
      </div>

      <div className="row__body">
        <div className="row__name t-body-5" title={d.name}>
          {d.name}
        </div>
        <div className="row__meta t-caption-4">
          <span className={`badge ${info.tone}`}>
            {info.dot ? <span className={info.dot} aria-hidden="true" /> : null}
            {info.text}
          </span>
          <span className="row__source">{SOURCE_LABEL[d.source] ?? d.source}</span>
          <span>{d.connections} connections</span>
          {d.error ? (
            <span className="row__error" title={d.error}>
              {d.error}
            </span>
          ) : null}
        </div>
        <div className="progress" style={{ marginTop: "var(--spacing-50)" }} role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100} aria-label="Progress">
          <div className={bar(d)} style={{ width: `${d.status === "pendingApproval" ? 100 : Math.max(pct, 1.5)}%` }} />
        </div>
      </div>

      <div className="row__spark">
        {running && d.samples.length > 2 ? <Sparkline data={d.samples} width={160} height={28} /> : null}
      </div>

      <div className="row__numbers t-caption-1">
        {formatSpeed(d.speed)}
        <small className="t-caption-5">
          {formatBytes(d.downloaded)} of {formatBytes(d.size)}
        </small>
      </div>

      <div className="row__end">
        <span className="row__numbers t-caption-1">{running ? formatEta(left, d.speed) : "—"}</span>
        <div className="row__actions" onClick={(e) => e.stopPropagation()}>
          {d.status === "pendingApproval" ? (
            <>
              <button className="btn btn--icon" title="Approve" aria-label={`Approve ${d.name}`} onClick={() => void attempt(set, () => api.approve([d.id]))}>
                <Icon name="check" size={16} />
              </button>
              <button className="btn btn--icon" title="Reject" aria-label={`Reject ${d.name}`} onClick={() => void attempt(set, () => api.reject([d.id]))}>
                <Icon name="x" size={16} />
              </button>
            </>
          ) : running ? (
            <button className="btn btn--icon" title="Pause" aria-label={`Pause ${d.name}`} onClick={() => void attempt(set, () => api.pause([d.id]))}>
              <Icon name="pause" size={16} />
            </button>
          ) : d.status === "paused" || d.status === "queued" ? (
            <button className="btn btn--icon" title={d.status === "queued" ? "Start" : "Resume"} aria-label={`${d.status === "queued" ? "Start" : "Resume"} ${d.name}`} onClick={() => void attempt(set, () => api.resume([d.id]))}>
              <Icon name="play" size={16} />
            </button>
          ) : d.status === "failed" ? (
            <button className="btn btn--icon" title="Retry" aria-label={`Retry ${d.name}`} onClick={() => void attempt(set, async () => { await api.retry([d.id]); await api.start([d.id]); })}>
              <Icon name="retry" size={16} />
            </button>
          ) : null}
          <button className="btn btn--icon" title="Show in folder" aria-label={`Show ${d.name} in folder`} onClick={() => void attempt(set, () => api.revealPath(d.saveDir))}>
            <Icon name="folder" size={16} />
          </button>
        </div>
      </div>
    </div>
  );
}
