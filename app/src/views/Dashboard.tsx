import { formatBytes, formatSpeed } from "../lib/format";
import { useStore } from "../lib/store";
import { DownloadRow } from "../components/DownloadRow";
import { Icon } from "../components/Icons";

const ACTIVE = new Set(["starting", "downloading", "verifying"]);

export function Dashboard({ onAdd }: { onAdd: () => void }) {
  const { state } = useStore();
  const stats = state.stats;
  const active = state.downloads.filter((download) => ACTIVE.has(download.status));
  const queued = state.downloads.filter((download) => download.status === "queued").length;
  const limit = state.settings?.globalSpeedLimit ?? 0;
  const pending = stats?.pendingCount ?? state.downloads.filter((d) => d.status === "pendingApproval").length;
  const completed = state.downloads.filter((download) => download.status === "completed").length;

  const metrics = [
    { label: "Current speed", value: formatSpeed(stats?.activeSpeed ?? 0), hint: stats?.activeCount ? `${stats.activeCount} active transfer${stats.activeCount === 1 ? "" : "s"}` : "No active transfers", icon: "gauge" as const, tone: "blue" },
    { label: "In queue", value: String(queued), hint: "Ready when you are", icon: "clock" as const, tone: "violet" },
    { label: "Waiting for approval", value: String(pending), hint: pending ? "Review before starting" : "Nothing needs your attention", icon: "shield" as const, tone: "amber" },
    { label: "Completed", value: String(completed), hint: "Files downloaded", icon: "check" as const, tone: "green" },
  ];

  return (
    <div className="content dashboard-content">
      <div className="content__inner dashboard-layout">
        <section className="dashboard-welcome" aria-labelledby="dashboard-heading">
          <div className="dashboard-welcome__copy">
            <span className="dashboard-eyebrow t-caption-3">FLOWGET · DOWNLOAD CENTER</span>
            <h1 id="dashboard-heading" className="t-heading-5">Your downloads, at a glance</h1>
            <p className="t-body-6">Keep transfers moving, review browser requests, and find your finished files.</p>
          </div>
          <button className="btn btn--primary dashboard-welcome__action" onClick={onAdd}>
            <Icon name="download" size={16} /> New download
          </button>
        </section>

        <section className="dashboard-metrics" aria-label="Download summary">
          {metrics.map((metric) => (
            <article className={`metric-card metric-card--${metric.tone}`} key={metric.label}>
              <div className="metric-card__top">
                <span className="metric-card__icon"><Icon name={metric.icon} size={17} /></span>
                <span className="metric-card__label t-caption-4">{metric.label}</span>
              </div>
              <strong className="metric-card__value t-heading-5">{metric.value}</strong>
              <span className="metric-card__hint t-caption-5">{metric.hint}</span>
              {metric.label === "Current speed" && limit > 0 ? <span className="metric-card__limit t-caption-5">Limit {formatSpeed(limit)}</span> : null}
            </article>
          ))}
        </section>

        <section className="dashboard-transfers" aria-labelledby="transfers-heading">
          <header className="dashboard-section-head">
            <div className="dashboard-section-head__title">
              <span className="dashboard-section-head__icon"><Icon name="zap" size={17} /></span>
              <div>
                <h2 id="transfers-heading" className="t-title-3">Active transfers</h2>
                <p className="t-caption-5">Live status from the download engine</p>
              </div>
            </div>
            <span className="dashboard-section-count t-caption-4">{active.length} active</span>
          </header>

          {active.length === 0 ? (
            <div className="dashboard-empty">
              <span className="dashboard-empty__icon"><Icon name="download" size={23} /></span>
              <h3 className="t-title-3">Nothing downloading right now</h3>
              <p className="t-body-6">Add a direct link to your queue, then choose Start whenever you’re ready.</p>
              <button className="btn btn--tertiary t-button-sm" onClick={onAdd}>Add a download</button>
            </div>
          ) : (
            <div className="list dashboard-transfer-list" role="grid" aria-label="Active transfers">
              {active.slice(0, 8).map((download) => <DownloadRow key={download.id} d={download} />)}
            </div>
          )}
        </section>

        <footer className="dashboard-footer t-caption-5">
          <span><span className={stats?.activeCount ? "dot dot--online" : "dot dot--off"} />Engine {stats?.activeCount ? "active" : "ready"}</span>
          <span>{formatBytes(stats?.freeDisk ?? 0)} available in the download location</span>
        </footer>
      </div>
    </div>
  );
}
