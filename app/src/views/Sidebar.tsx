import { counts, useStore } from "../lib/store";
import type { View } from "../lib/types";
import { Icon, type IconName } from "../components/Icons";

const same = (a: View, b: View) => a.kind === b.kind;

function Nav({ view, icon, label, extra }: { view: View; icon: IconName; label: string; extra?: React.ReactNode }) {
  const { state, set } = useStore();
  const current = same(state.view, view);
  return (
    <button
      type="button"
      className="side-item t-body-5"
      aria-current={current ? "true" : undefined}
      onClick={() => set((s) => ({ ...s, view, selected: [] }))}
    >
      <span className="side-item__icon">
        <Icon name={icon} size={16} />
      </span>
      <span className="side-item__label">{label}</span>
      {extra}
    </button>
  );
}

const Count = ({ n, attention }: { n: number; attention?: boolean }) =>
  n ? <span className={attention ? "count count--attention t-caption-3" : "count t-caption-3"}>{n}</span> : null;

export function Sidebar() {
  const { state } = useStore();
  const c = counts(state.downloads);
  return (
    <aside className="sidebar" aria-label="Library">
      <div className="side-group t-caption-3">Library</div>
      <Nav view={{ kind: "dashboard" }} icon="gauge" label="Dashboard" />
      <Nav view={{ kind: "all" }} icon="layers" label="All downloads" extra={<Count n={c.all} />} />
      <Nav view={{ kind: "active" }} icon="zap" label="Active" extra={<Count n={c.active} />} />
      <Nav view={{ kind: "pending" }} icon="bell" label="Pending approval" extra={<Count n={c.pending} attention />} />
      <Nav view={{ kind: "queued" }} icon="clock" label="Queued" extra={<Count n={c.queued} />} />
      <Nav view={{ kind: "completed" }} icon="check" label="Completed" extra={<Count n={c.completed} />} />
      <Nav view={{ kind: "paused" }} icon="pause" label="Paused" extra={<Count n={c.paused} />} />
      <Nav view={{ kind: "failed" }} icon="reject" label="Failed" extra={<Count n={c.failed} />} />
      <Nav view={{ kind: "history" }} icon="clock" label="History" />

      <div className="side-group t-caption-3">Browsers</div>
      <div className="side-item t-body-5" style={{ cursor: "default" }}>
        <span className="dot dot--online" aria-hidden="true" />
        <span className="side-item__label">Chrome</span>
        <span className="t-caption-5" style={{ color: "var(--text-tertiary)" }}>connected</span>
      </div>
      <div className="side-item t-body-5" style={{ cursor: "default" }}>
        <span className="dot dot--idle" aria-hidden="true" />
        <span className="side-item__label">Firefox</span>
        <span className="t-caption-5" style={{ color: "var(--text-tertiary)" }}>waiting</span>
      </div>

      <div style={{ flex: 1 }} />
      <Nav view={{ kind: "settings" }} icon="settings" label="Settings" />
      <div className="t-caption-5" style={{ padding: "var(--spacing-75) var(--spacing-100) 0", color: "var(--text-tertiary)" }}>
        DeveloApp
      </div>
    </aside>
  );
}
