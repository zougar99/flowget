import { formatBytes, formatSpeed } from "../lib/format";
import { rowsFor, useStore } from "../lib/store";
import { DownloadRow } from "../components/DownloadRow";
import { Icon } from "../components/Icons";

export function Dashboard() {
  const { state } = useStore();
  const stats = state.stats;
  const rows = rowsFor(state).filter((d) => d.status !== "completed").slice(0, 7);
  const speedLimit = state.settings?.globalSpeedLimit ?? 0;

  return (
    <div className="content">
      <div className="cards">
        <div className="card">
          <div className="card__label">Download speed</div>
          <div className="card__value">{formatSpeed(stats?.activeSpeed ?? 0)}</div>
          <div className="card__hint">
            {stats?.activeCount ?? 0} active · limit{" "}
            {speedLimit > 0 ? formatSpeed(speedLimit) : "none"}
          </div>
        </div>
        <div className="card">
          <div className="card__label">Waiting for you</div>
          <div className="card__value" style={{ color: (stats?.pendingCount ?? 0) > 0 ? "var(--warn)" : undefined }}>
            {stats?.pendingCount ?? 0}
          </div>
          <div className="card__hint">captured by the browser, not started</div>
        </div>
        <div className="card">
          <div className="card__label">Queued</div>
          <div className="card__value">{stats?.queuedCount ?? 0}</div>
          <div className="card__hint">waiting for a slot</div>
        </div>
        <div className="card">
          <div className="card__label">Free on disk</div>
          <div className="card__value">{formatBytes(stats?.freeDisk ?? 0)}</div>
          <div className="card__hint">download folder</div>
        </div>
      </div>

      <div style={{ display: "flex", alignItems: "center", gap: 8, margin: "4px 0 10px" }}>
        <Icon name="zap" size={14} />
        <span style={{ fontWeight: "var(--weight-semibold)" }}>In progress</span>
        <span style={{ color: "var(--text-tertiary)", fontSize: "var(--text-sm)" }}>
          {rows.length} item{rows.length === 1 ? "" : "s"}
        </span>
      </div>

      {rows.length === 0 ? (
        <div className="empty">
          <Icon name="check" size={28} />
          <h2>Nothing running</h2>
          <p>Add a link with <strong>Add URL</strong>, or let the browser capture send something here for approval.</p>
        </div>
      ) : (
        <div className="list">
          {rows.map((d) => (
            <DownloadRow key={d.id} d={d} />
          ))}
        </div>
      )}
    </div>
  );
}
