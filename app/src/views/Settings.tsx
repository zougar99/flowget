import { api } from "../lib/api";
import { attempt, useStore } from "../lib/store";
import type { Settings as S } from "../lib/types";
import { Icon } from "../components/Icons";

function Toggle({ on, onChange, label, hint }: { on: boolean; onChange: (v: boolean) => void; label: string; hint?: string }) {
  return (
    <label style={{ display: "flex", alignItems: "center", gap: 12, padding: "10px 0", cursor: "pointer" }}>
      <div style={{ flex: 1 }}>
        <div>{label}</div>
        {hint ? <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)", marginTop: 2 }}>{hint}</div> : null}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={on}
        onClick={() => onChange(!on)}
        style={{
          width: 38,
          height: 22,
          borderRadius: 999,
          background: on ? "var(--accent)" : "var(--surface-active)",
          position: "relative",
          transition: "background var(--dur-fast)",
          border: "1px solid var(--border)",
        }}
      >
        <span
          style={{
            position: "absolute",
            top: 2,
            left: on ? 18 : 2,
            width: 16,
            height: 16,
            borderRadius: "50%",
            background: "#fff",
            transition: "left var(--dur-fast) var(--ease-out)",
          }}
        />
      </button>
    </label>
  );
}

const ACCENTS: NonNullable<S["accent"]>[] = ["flow", "violet", "cyan", "emerald", "amber", "rose"];

export function SettingsView() {
  const { state, set } = useStore();
  const s = state.settings;
  if (!s) return null;

  const patch = (p: Partial<S>) => {
    // The theme/accent are attributes on <html>: applied before the round-trip
    // so the change is instant, and the backend keeps the preference.
    if (p.theme) document.documentElement.dataset.theme = p.theme;
    if (p.accent) document.documentElement.dataset.accent = p.accent;
    set((st) => ({ ...st, settings: st.settings ? { ...st.settings, ...p } : st.settings }));
    void attempt(set, () => api.updateSettings(p));
  };

  return (
    <div className="content" style={{ maxWidth: 720 }}>
      <Section title="Appearance" icon="sun">
        <div style={{ display: "flex", gap: 8, marginBottom: 8 }}>
          {(["dark", "light"] as const).map((t) => (
            <button key={t} className={s.theme === t ? "btn btn--primary" : "btn"} onClick={() => patch({ theme: t })}>
              <Icon name={t === "dark" ? "moon" : "sun"} size={14} /> {t}
            </button>
          ))}
        </div>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <span style={{ color: "var(--text-secondary)", fontSize: "var(--text-sm)", marginRight: 4 }}>Accent</span>
          {ACCENTS.map((a) => (
            <button
              key={a}
              title={a}
              onClick={() => patch({ accent: a })}
              style={{
                width: 24,
                height: 24,
                borderRadius: "50%",
                background: `var(--swatch-${a})`,
                border: s.accent === a ? "2px solid var(--text-primary)" : "2px solid transparent",
                outline: "1px solid var(--border)",
              }}
            />
          ))}
        </div>
      </Section>

      <Section title="Browser" icon="globe">
        <Toggle
          label="Require approval for captured downloads"
          hint="A capture waits in Pending Approval until you say yes. Turning this off lets the browser start downloads on its own."
          on={s.requireApproval}
          onChange={(v) => patch({ requireApproval: v })}
        />
        <Toggle label="Capture links" hint="Clicks on downloadable files are sent to FlowGet." on={s.captureLinks} onChange={(v) => patch({ captureLinks: v })} />
        <Toggle label="Capture media" hint="Video and audio streams are offered to FlowGet instead of the browser." on={s.captureMedia} onChange={(v) => patch({ captureMedia: v })} />
      </Section>

      <Section title="Engine" icon="gauge">
        <div style={{ display: "flex", alignItems: "center", gap: 12, padding: "10px 0" }}>
          <div style={{ flex: 1 }}>
            <div>Connections per download</div>
            <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>1–32; the server's cap still applies</div>
          </div>
          <input
            type="number"
            min={1}
            max={32}
            value={s.maxConnections}
            onChange={(e) => patch({ maxConnections: Math.max(1, Math.min(32, Number(e.target.value) || 1)) })}
            style={{ width: 68, height: 30, borderRadius: 6, border: "1px solid var(--border)", background: "var(--surface-raised)", padding: "0 8px" }}
          />
        </div>
        <Toggle label="Start on launch" hint="Queue items marked as resumable continue when the app opens." on={s.autoStart} onChange={(v) => patch({ autoStart: v })} />
      </Section>

      <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)", padding: "14px 0" }}>
        FlowGet {state.version} · engine {state.stats ? "running" : "starting"} · a DeveloApp product
      </div>
    </div>
  );
}

function Section({ title, icon, children }: { title: string; icon: "sun" | "globe" | "gauge"; children: React.ReactNode }) {
  return (
    <div className="card" style={{ marginBottom: 14 }}>
      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 6 }}>
        <Icon name={icon} size={15} />
        <span style={{ fontWeight: "var(--weight-semibold)" }}>{title}</span>
      </div>
      {children}
    </div>
  );
}
