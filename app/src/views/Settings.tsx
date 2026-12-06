import { api } from "../lib/api";
import { attempt, useStore } from "../lib/store";
import type { Settings as S } from "../lib/types";
import { Icon, type IconName } from "../components/Icons";

function Field({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="field">
      <div className="field__body">
        <span className="field__label t-title-3">{label}</span>
        {hint ? <span className="field__hint t-caption-5">{hint}</span> : null}
      </div>
      {children}
    </div>
  );
}

function Switch({ on, onChange, label, hint }: { on: boolean; onChange: (v: boolean) => void; label: string; hint?: string }) {
  return (
    <div className="field">
      <div className="field__body">
        <span className="field__label t-title-3">{label}</span>
        {hint ? <span className="field__hint t-caption-5">{hint}</span> : null}
      </div>
      <button type="button" role="switch" aria-checked={on} aria-label={label} className="switch" onClick={() => onChange(!on)}>
        <span className="switch__knob" />
      </button>
    </div>
  );
}

const ACCENTS: NonNullable<S["accent"]>[] = ["flow", "violet", "cyan", "emerald", "amber", "rose"];
const SWATCH: Record<string, string> = {
  flow: "var(--core-primary-500)",
  violet: "var(--core-secondary-500)",
  cyan: "var(--core-accent-500)",
  emerald: "var(--core-green-500)",
  amber: "var(--core-yellow-500)",
  rose: "var(--core-red-500)",
};

function Section({ title, icon, children }: { title: string; icon: IconName; children: React.ReactNode }) {
  return (
    <section className="card">
      <div className="card__header">
        <span className="card__icon">
          <Icon name={icon} size={16} />
        </span>
        <span className="t-title-3">{title}</span>
      </div>
      {children}
    </section>
  );
}

export function SettingsView() {
  const { state, set } = useStore();
  const s = state.settings;
  if (!s) return null;

  const patch = (p: Partial<S>) => {
    // Theme and accent are attributes on <html>: applied before the round trip
    // so the change is instant, and the backend keeps the preference.
    if (p.theme) document.documentElement.dataset.theme = p.theme;
    if (p.accent) document.documentElement.dataset.accent = p.accent;
    set((st) => ({ ...st, settings: st.settings ? { ...st.settings, ...p } : st.settings }));
    void attempt(set, () => api.updateSettings(p));
  };

  return (
    <div className="content">
      <div className="content__inner settings">
        <Section title="Appearance" icon="sun">
          <Field label="Theme">
            <div className="field__row">
              {(["dark", "light"] as const).map((t) => (
                <button key={t} className={s.theme === t ? "btn btn--primary t-button-sm" : "btn btn--tertiary t-button-sm"} aria-pressed={s.theme === t} onClick={() => patch({ theme: t })}>
                  <Icon name={t === "dark" ? "moon" : "sun"} size={14} /> {t === "dark" ? "Dark" : "Light"}
                </button>
              ))}
            </div>
          </Field>
          <div className="divider" />
          <Field label="Accent" hint="One accent at a time. It moves the buttons, the selection and the progress fill.">
            <div className="swatches" role="radiogroup" aria-label="Accent colour">
              {ACCENTS.map((a) => (
                <button
                  key={a}
                  role="radio"
                  aria-checked={s.accent === a}
                  aria-label={a}
                  title={a}
                  className="swatch"
                  style={{ background: SWATCH[a] }}
                  onClick={() => patch({ accent: a })}
                />
              ))}
            </div>
          </Field>
        </Section>

        <Section title="Browser" icon="globe">
          <Switch
            label="Require approval for captured downloads"
            hint="A capture waits in Pending approval until you say yes. Turning this off lets the browser start downloads on its own."
            on={s.requireApproval}
            onChange={(v) => patch({ requireApproval: v })}
          />
          <div className="divider" />
          <Switch label="Capture links" hint="A click on a downloadable file is offered to FlowGet." on={s.captureLinks} onChange={(v) => patch({ captureLinks: v })} />
          <div className="divider" />
          <Switch label="Capture media" hint="Video and audio streams are offered to FlowGet instead of the browser." on={s.captureMedia} onChange={(v) => patch({ captureMedia: v })} />
        </Section>

        <Section title="Engine" icon="gauge">
          <Field label="Connections per download" hint="1 to 32. The server's own cap still applies.">
            <input
              className="number t-body-6"
              type="number"
              min={1}
              max={32}
              value={s.maxConnections}
              aria-label="Connections per download"
              onChange={(e) => patch({ maxConnections: Math.max(1, Math.min(32, Number(e.target.value) || 1)) })}
            />
          </Field>
          <div className="divider" />
          <Switch label="Start on launch" hint="Items marked resumable continue when the app opens." on={s.autoStart} onChange={(v) => patch({ autoStart: v })} />
        </Section>

        <div className="t-caption-5" style={{ color: "var(--text-tertiary)", padding: "var(--spacing-100) 0 var(--spacing-300)" }}>
          FlowGet {state.version}, a DeveloApp product
        </div>
      </div>
    </div>
  );
}
