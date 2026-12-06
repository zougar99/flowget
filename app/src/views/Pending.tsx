import { api } from "../lib/api";
import { attempt, useStore } from "../lib/store";
import { DownloadRow } from "../components/DownloadRow";
import { Icon } from "../components/Icons";

/** The screen the whole browser policy exists for: nothing here has fetched a
 *  byte, and nothing will until a person says yes. */
export function Pending() {
  const { state, set } = useStore();
  const rows = state.downloads.filter((d) => d.status === "pendingApproval");
  const ids = rows.map((d) => d.id);

  return (
    <div className="content">
      <div className="content__inner">
        <div className="notice" role="status">
          <span className="notice__icon">
            <Icon name="bell" size={18} />
          </span>
          <div className="notice__body">
            <span className="notice__title t-title-3">A capture is a request, not a download</span>
            <span className="notice__text t-body-6">
              {rows.length === 0
                ? "Nothing is waiting for you."
                : `${rows.length} item${rows.length === 1 ? "" : "s"} came from the browser and stays here until you approve or reject ${rows.length === 1 ? "it" : "them"}.`}
            </span>
          </div>
          {rows.length > 0 ? (
            <div className="notice__actions">
              <button className="btn btn--primary t-button-sm" onClick={() => void attempt(set, () => api.approve(ids))}>
                <Icon name="check" size={14} /> Approve all
              </button>
              <button className="btn btn--tertiary t-button-sm" onClick={() => void attempt(set, () => api.reject(ids))}>
                <Icon name="x" size={14} /> Reject all
              </button>
            </div>
          ) : null}
        </div>

        {rows.length === 0 ? (
          <div className="empty">
            <Icon name="shield" size={30} />
            <h2 className="t-title-2">No pending captures</h2>
            <p className="t-body-6">
              When the extension sends a link it lands here first. Turning off “Require approval” in Settings
              is a deliberate choice, and it is on by default.
            </p>
          </div>
        ) : (
          <div className="list" role="grid" aria-label="Pending approval">
            {rows.map((d) => (
              <DownloadRow key={d.id} d={d} />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
