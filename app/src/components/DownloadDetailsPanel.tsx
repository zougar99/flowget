import { api } from "../lib/api";
import { attempt, useStore } from "../lib/store";
import { formatBytes, formatEta, formatSpeed, percent } from "../lib/format";
import type { Download } from "../lib/types";
import { Icon } from "./Icons";
import { Sparkline } from "./Sparkline";

export function DownloadDetailsPanel({ download }: { download: Download }) {
  const { set } = useStore();
  const pct = percent(download.downloaded, download.size);
  const active = download.status === "starting" || download.status === "downloading" || download.status === "verifying";
  const resumable = download.status === "queued" || download.status === "paused";
  const eta = active ? formatEta(Math.max(0, download.size - download.downloaded), download.speed) : "—";
  const statusLabel: Record<Download["status"], string> = {
    pendingApproval: "Needs approval", queued: "Queued", starting: "Starting", downloading: "Downloading",
    paused: "Paused", verifying: "Verifying", completed: "Completed", failed: "Failed", cancelled: "Cancelled",
  };

  return (
    <section className="download-details" aria-labelledby="details-heading">
      <header className="download-details__header">
        <div className="download-details__file-icon"><Icon name="download" size={20} /></div>
        <div className="download-details__title">
          <h2 id="details-heading" className="t-title-3" title={download.name}>{download.name}</h2>
          <p className="t-caption-5" title={download.url}>{download.url}</p>
        </div>
          <span className={`detail-status detail-status--${download.status}`}>
          <span className="detail-status__dot" />{statusLabel[download.status]}
        </span>
        <button className="btn btn--icon" aria-label="Close details" title="Close details" onClick={() => set((s) => ({ ...s, selected: s.selected.filter((id) => id !== download.id) }))}>
          <Icon name="x" size={16} />
        </button>
      </header>

      <div className="download-details__progress">
        <div className="download-details__progress-line">
          <strong>{pct.toFixed(1)}<span>%</span></strong>
          <span>{formatBytes(download.downloaded)} <i>of</i> {download.size ? formatBytes(download.size) : "unknown size"}</span>
          <span className="download-details__spacer" />
          <div className="detail-stat"><small>Speed</small><b>{formatSpeed(download.speed)}</b></div>
          <div className="detail-stat"><small>Time left</small><b>{eta}</b></div>
          <div className="detail-stat"><small>Connections</small><b>{download.connections}</b></div>
        </div>
        <div className="detail-progress" role="progressbar" aria-label="Download progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(pct)}>
          <div className="detail-progress__fill" style={{ width: `${pct}%` }} />
        </div>
      </div>

      <div className="download-details__body">
        <div className="download-details__meta">
          <div className="detail-meta-card"><small>Destination</small><b title={`${download.saveDir}/${download.name}`}>{download.saveDir}</b></div>
          <div className="detail-meta-card"><small>Source</small><b>{download.source === "manual" ? "Added manually" : download.source}</b></div>
          <div className="detail-meta-card"><small>Category</small><b>{download.category}</b></div>
          <div className="detail-meta-card"><small>File size</small><b>{download.size ? formatBytes(download.size) : "Not reported"}</b></div>
        </div>
        <div className="download-details__chart">
          <div className="download-details__chart-head"><span>Transfer speed</span><small>recent samples</small></div>
          {download.samples.length > 1 ? <Sparkline data={download.samples} width={360} height={92} /> : <div className="chart-empty">Speed history will appear as the transfer runs.</div>}
        </div>
      </div>

      {download.error ? <p className="download-details__error" role="status">{download.error}</p> : null}

      <footer className="download-details__actions">
        <span className="download-details__integrity"><Icon name="shield" size={15} /> Details for this download</span>
        <div className="download-details__buttons">
          {active ? <button className="btn btn--tertiary t-button-sm" onClick={() => void attempt(set, () => api.pause([download.id]))}><Icon name="pause" size={14} /> Pause</button> : null}
          {resumable ? <button className="btn btn--primary t-button-sm" onClick={() => void attempt(set, () => api.resume([download.id]))}><Icon name="play" size={14} /> {download.status === "queued" ? "Start" : "Resume"}</button> : null}
          {download.status === "pendingApproval" ? <button className="btn btn--primary t-button-sm" onClick={() => void attempt(set, () => api.approve([download.id]))}><Icon name="check" size={14} /> Approve</button> : null}
        </div>
      </footer>
    </section>
  );
}
