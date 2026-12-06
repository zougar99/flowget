import { api } from "../lib/api";
import { attempt, useStore } from "../lib/store";
import { DownloadRow } from "../components/DownloadRow";
import { Icon } from "../components/Icons";
import type { Download } from "../lib/types";

/** The screen the whole browser policy exists for: nothing here has fetched a
 *  byte, and nothing will until a person says yes. */
export function Pending() {
  const { state, set } = useStore();
  const rows: Download[] = state.downloads.filter((d) => d.status === "pendingApproval");
  const ids = rows.map((d) => d.id);

  return (
    <div className="content">
      <div className="card" style={{ display: "flex", gap: 14, alignItems: "center", marginBottom: 14 }}>
        <div className="row__icon" style={{ width: 42, height: 42, color: "var(--warn)" }}>
          <Icon name="bell" size={20} />
        </div>
        <div style={{ flex: 1 }}>
          <div style={{ fontWeight: "var(--weight-semibold)" }}>A capture is a request, not a download</div>
          <div style={{ color: "var(--text-secondary)", fontSize: "var(--text-sm)", marginTop: 2 }}>
            {rows.length === 0
              ? "Nothing is waiting for you."
              : `${rows.length} item${rows.length === 1 ? "" : "s"} came from the browser and will stay here until you approve or reject ${rows.length === 1 ? "it" : "them"}.`}
          </div>
        </div>
        {rows.length > 0 ? (
          <div style={{ display: "flex", gap: 8 }}>
            <button className="btn btn--primary" onClick={() => void attempt(set, () => api.approve(ids))}>
              <Icon name="check" size={14} /> Approve all
            </button>
            <button className="btn btn--ghost" onClick={() => void attempt(set, () => api.reject(ids))}>
              <Icon name="x" size={14} /> Reject all
            </button>
          </div>
        ) : null}
      </div>

      {rows.length === 0 ? (
        <div className="empty">
          <Icon name="shield" size={30} />
          <h2>No pending captures</h2>
          <p>When the extension sends a link, it lands here first. To let captures start on their own, turn off
            “Require approval” in Settings — that is a deliberate choice, and it is off by default.</p>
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
