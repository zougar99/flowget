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
      className="side-item"
      aria-current={current ? "true" : undefined}
      onClick={() => set((s) => ({ ...s, view, selected: [] }))}
    >
      <Icon name={icon} size={15} />
      <span className="side-item__label">{label}</span>
      {extra}
    </button>
  );
}

export function Sidebar() {
  const { state } = useStore();
  const c = counts(state.downloads);
  return (
    <aside className="sidebar" aria-label="Library">
      <div className="side-group">Library</div>
      <Nav view={{ kind: "dashboard" }} icon="gauge" label="Dashboard" />
      <Nav view={{ kind: "all" }} icon="layers" label="All downloads" extra={c.all ? <span className="count">{c.all}</span> : null} />
      <Nav view={{ kind: "active" }} icon="zap" label="Active" extra={c.active ? <span className="count">{c.active}</span> : null} />
      <Nav
        view={{ kind: "pending" }}
        icon="bell"
        label="Pending approval"
        extra={c.pending ? <span className="count" style={{ background: "var(--warn)", color: "#1b1300" }}>{c.pending}</span> : null}
      />
      <Nav view={{ kind: "queued" }} icon="clock" label="Queued" extra={c.queued ? <span className="count">{c.queued}</span> : null} />
      <Nav view={{ kind: "completed" }} icon="check" label="Completed" extra={c.completed ? <span className="count">{c.completed}</span> : null} />
      <Nav view={{ kind: "paused" }} icon="pause" label="Paused" extra={c.paused ? <span className="count">{c.paused}</span> : null} />
      <Nav view={{ kind: "failed" }} icon="reject" label="Failed" extra={c.failed ? <span className="count">{c.failed}</span> : null} />
      <Nav view={{ kind: "history" }} icon="clock" label="History" />

      <div className="side-group">Browser</div>
      <div className="side-item" style={{ cursor: "default" }}>
        <span className="dot" />
        <span className="side-item__label">Chrome · connected</span>
      </div>
      <div className="side-item" style={{ cursor: "default" }}>
        <span className="dot dot--wait" />
        <span className="side-item__label">Firefox · waiting</span>
      </div>

      <div style={{ flex: 1 }} />
      <Nav view={{ kind: "settings" }} icon="settings" label="Settings" />
      <div style={{ padding: "6px 10px 2px", fontSize: "var(--text-2xs)", color: "var(--text-tertiary)" }}>
        DeveloApp
      </div>
    </aside>
  );
}
