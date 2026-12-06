import { formatBytes, formatSpeed } from "../lib/format";
import { rowsFor, useStore } from "../lib/store";
import { DownloadRow } from "../components/DownloadRow";
import { Icon } from "../components/Icons";

export function Dashboard() {
  const { state } = useStore();
  const stats = state.stats;
  const rows = rowsFor(state).filter((d) => d.status !== "completed").slice(0, 7);
  const limit = state.settings?.globalSpeedLimit ?? 0;
  const pending = stats?.pendingCount ?? 0;

  return (
    <div className="content">
      <div className="content__inner">
        <div className="cards">
          <div className="card stat">
            <span className="stat__label t-caption-3">Download speed</span>
            <span className="stat__value t-heading-6">{formatSpeed(stats?.activeSpeed ?? 0)}</span>
            <span className="stat__hint t-caption-5">
              {stats?.activeCount ?? 0} active, limit {limit > 0 ? formatSpeed(limit) : "none"}
            </span>
          </div>
          <div className={pending > 0 ? "card stat stat--attention" : "card stat"}>
            <span className="stat__label t-caption-3">Waiting for you</span>
            <span className="stat__value t-heading-6">{pending}</span>
            <span className="stat__hint t-caption-5">captured, not started</span>
          </div>
          <div className="card stat">
            <span className="stat__label t-caption-3">Queued</span>
            <span className="stat__value t-heading-6">{stats?.queuedCount ?? 0}</span>
            <span className="stat__hint t-caption-5">waiting for a slot</span>
          </div>
          <div className="card stat">
            <span className="stat__label t-caption-3">Free on disk</span>
            <span className="stat__value t-heading-6">{formatBytes(stats?.freeDisk ?? 0)}</span>
            <span className="stat__hint t-caption-5">in the download folder</span>
          </div>
        </div>

        <div className="section-head">
          <Icon name="zap" size={15} />
          <span className="t-title-3">In progress</span>
          <span className="section-head__count t-caption-4">
            {rows.length} {rows.length === 1 ? "item" : "items"}
          </span>
        </div>

        {rows.length === 0 ? (
          <div className="empty">
            <Icon name="check" size={28} />
            <h2 className="t-title-2">Nothing running</h2>
            <p className="t-body-6">
              Add a link with Add URL, or let the browser capture send something here for approval.
            </p>
          </div>
        ) : (
          <div className="list" role="grid" aria-label="In progress">
            {rows.map((d) => (
              <DownloadRow key={d.id} d={d} />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
