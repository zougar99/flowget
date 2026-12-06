// The "Foundations" frame, as a route: every token rendered by the variable it
// is, so editing tokens.css updates this page without touching the page. It is
// a design tool, not a product screen: it is at /#foundations and nothing links
// to it from the window.
import { useState } from "react";
import { Icon, type IconName } from "../components/Icons";

const CORE: Record<string, string[]> = {
  primary: ["0", "50", "100", "150", "200", "300", "400", "500", "600", "700", "800", "900", "1000"],
  secondary: ["0", "50", "100", "150", "200", "300", "400", "500", "600", "700", "800", "900", "1000"],
  accent: ["0", "50", "100", "150", "200", "300", "400", "500", "600", "700", "800", "900", "1000"],
  gray: ["0", "50", "100", "150", "200", "300", "400", "500", "600", "700", "750", "800", "850", "870", "900", "1000"],
  red: ["0", "100", "200", "300", "400", "500", "600", "700", "800", "900"],
  green: ["0", "100", "200", "300", "400", "500", "600", "700", "800", "900"],
  yellow: ["0", "100", "200", "300", "400", "500", "600", "700", "800", "900"],
};

const SYSTEM = [
  {
    group: "Surface",
    roles: ["surface-primary", "surface-primary-subtle", "surface-secondary", "surface-secondary-hover", "surface-secondary-selected", "surface-tertiary", "surface-warning-subtle", "surface-error-subtle", "surface-success-subtle", "surface-info-subtle"],
  },
  {
    group: "Action",
    roles: ["action-primary", "action-primary-hover", "action-primary-click", "action-secondary", "action-secondary-hover", "action-danger", "action-warning"],
  },
  {
    group: "Text",
    roles: ["text-primary", "text-secondary", "text-tertiary", "text-on-action", "text-on-secondary", "text-info", "text-warning", "text-error", "text-success"],
  },
  {
    group: "Border",
    roles: ["border-primary", "border-tertiary", "border-action-primary", "border-warning", "border-error", "border-success"],
  },
  { group: "Icon", roles: ["icon-default", "icon-secondary", "icon-subtle", "icon-disabled", "icon-info", "icon-warning", "icon-error", "icon-success"] },
];

const SPACING = ["0", "25", "50", "75", "100", "200", "300", "400", "500", "600", "700", "800", "900"];
const SPACING_PX: Record<string, number> = { "0": 0, "25": 2, "50": 4, "75": 8, "100": 12, "200": 16, "300": 24, "400": 32, "500": 40, "600": 48, "700": 64, "800": 80, "900": 96 };
const RADII = ["0", "2", "4", "6", "8", "12", "16", "24", "full"];
const TYPES: [string, string[], string][] = [
  ["Heading", ["t-heading-3", "t-heading-4", "t-heading-5", "t-heading-6"], "36 / 30 / 24 / 20"],
  ["Title", ["t-title-1", "t-title-2", "t-title-3", "t-title-4", "t-title-5"], "20 / 18 / 16 / 14 / 12"],
  ["Body", ["t-body-1", "t-body-2", "t-body-3", "t-body-4", "t-body-5", "t-body-6"], "16 and 14, three weights each"],
  ["Button", ["t-button-md", "t-button-sm", "t-button-xsm"], "16 / 14 / 12 semibold"],
  ["Caption", ["t-caption-1", "t-caption-2", "t-caption-3", "t-caption-4", "t-caption-5"], "14 / 12"],
];
const BUTTON_TYPES: [string, string][] = [
  ["Primary", "btn btn--primary"],
  ["Secondary", "btn"],
  ["Tertiary", "btn btn--tertiary"],
  ["Danger", "btn btn--danger"],
  ["Warning", "btn btn--warning"],
];
const STATES = ["Default", "Hover", "Pressed", "Focus", "Disabled"];

export function Foundations() {
  const [theme, setTheme] = useState<"dark" | "light">("dark");
  const [accent, setAccent] = useState("flow");

  const apply = (t: "dark" | "light", a: string) => {
    setTheme(t);
    setAccent(a);
    document.documentElement.dataset.theme = t;
    document.documentElement.dataset.accent = a;
  };

  return (
    <div className="content" style={{ userSelect: "text" }}>
      <div className="content__inner" style={{ display: "flex", flexDirection: "column", gap: "var(--spacing-400)" }}>
        <header style={{ display: "flex", alignItems: "flex-end", gap: "var(--spacing-200)", flexWrap: "wrap" }}>
          <div style={{ flex: 1, minWidth: 280 }}>
            <h1 className="t-heading-4" style={{ margin: 0 }}>Foundations</h1>
            <p className="t-body-6" style={{ color: "var(--text-secondary)", margin: "var(--spacing-50) 0 0" }}>
              Every sample below is painted by the token it names. Change a value in tokens.css and this page changes with it.
            </p>
          </div>
          <div style={{ display: "flex", gap: "var(--spacing-75)", alignItems: "center" }}>
            {(["dark", "light"] as const).map((t) => (
              <button key={t} className={theme === t ? "btn btn--primary t-button-sm" : "btn btn--tertiary t-button-sm"} onClick={() => apply(t, accent)}>
                {t === "dark" ? "Dark" : "Light"}
              </button>
            ))}
            <select
              className="number t-body-6"
              style={{ width: 120 }}
              value={accent}
              aria-label="Accent"
              onChange={(e) => apply(theme, e.target.value)}
            >
              {["flow", "violet", "cyan", "emerald", "amber", "rose"].map((a) => (
                <option key={a} value={a}>{a}</option>
              ))}
            </select>
          </div>
        </header>

        {Object.entries(CORE).map(([palette, shades]) => (
          <section key={palette} className="card">
            <div className="card__header">
              <span className="t-title-3">Core Colors / {palette}</span>
              <span className="t-caption-5" style={{ color: "var(--text-tertiary)" }}>Layer 1, one mode, raw values</span>
            </div>
            <div style={{ display: "flex", gap: "var(--spacing-25)", flexWrap: "wrap" }}>
              {shades.map((s) => (
                <div key={s} style={{ display: "flex", flexDirection: "column", gap: "var(--spacing-25)", width: 64 }}>
                  <div style={{ height: 44, borderRadius: "var(--radius-6)", background: `var(--core-${palette}-${s})`, border: "1px solid var(--border-primary)" }} />
                  <span className="t-caption-5" style={{ color: "var(--text-tertiary)", fontFamily: "var(--font-mono)" }}>{s}</span>
                </div>
              ))}
            </div>
          </section>
        ))}

        <section className="card">
          <div className="card__header">
            <span className="t-title-3">Color System, both modes side by side</span>
            <span className="t-caption-5" style={{ color: "var(--text-tertiary)" }}>Layer 2, every value an alias</span>
          </div>
          <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)", gap: "var(--spacing-300)" }}>
            {(["dark", "light"] as const).map((mode) => (
              <div key={mode} data-theme={mode} style={{ background: "var(--surface-primary)", borderRadius: "var(--radius-8)", padding: "var(--spacing-200)", border: "1px solid var(--border-primary)" }}>
                <div className="t-title-4" style={{ color: "var(--text-secondary)", paddingBottom: "var(--spacing-100)" }}>{mode}</div>
                {SYSTEM.map(({ group, roles }) => (
                  <div key={group} style={{ paddingBottom: "var(--spacing-100)" }}>
                    <div className="t-caption-3" style={{ color: "var(--text-tertiary)", paddingBottom: "var(--spacing-50)" }}>{group}</div>
                    {roles.map((role) => (
                      <div key={role} style={{ display: "flex", alignItems: "center", gap: "var(--spacing-75)", padding: "2px 0" }}>
                        <span
                          style={{
                            width: 18, height: 18, borderRadius: "var(--radius-4)", flex: "none",
                            background: `var(--${role})`, border: "1px solid var(--border-primary)",
                          }}
                        />
                        <span className="t-caption-5" style={{ color: "var(--text-secondary)", fontFamily: "var(--font-mono)" }}>{role}</span>
                      </div>
                    ))}
                  </div>
                ))}
              </div>
            ))}
          </div>
        </section>

        <section className="card">
          <div className="card__header"><span className="t-title-3">Spacing</span></div>
          <div style={{ display: "flex", flexDirection: "column", gap: "var(--spacing-50)" }}>
            {SPACING.map((s) => (
              <div key={s} style={{ display: "flex", alignItems: "center", gap: "var(--spacing-100)" }}>
                <span className="t-caption-5" style={{ width: 104, color: "var(--text-tertiary)", fontFamily: "var(--font-mono)" }}>spacing/{s}</span>
                <div style={{ width: `var(--spacing-${s})`, height: 12, background: "var(--action-primary)", borderRadius: "var(--radius-2)" }} />
                <span className="t-caption-5" style={{ color: "var(--text-tertiary)" }}>{SPACING_PX[s]}px</span>
              </div>
            ))}
          </div>
        </section>

        <section className="card">
          <div className="card__header"><span className="t-title-3">Radius</span></div>
          <div style={{ display: "flex", gap: "var(--spacing-200)", flexWrap: "wrap" }}>
            {RADII.map((r) => (
              <div key={r} style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: "var(--spacing-50)" }}>
                <div style={{ width: 64, height: 64, background: "var(--surface-tertiary)", border: "1px solid var(--border-tertiary)", borderRadius: `var(--radius-${r})` }} />
                <span className="t-caption-5" style={{ color: "var(--text-tertiary)", fontFamily: "var(--font-mono)" }}>{r}</span>
              </div>
            ))}
          </div>
        </section>

        <section className="card">
          <div className="card__header"><span className="t-title-3">Text styles</span></div>
          <div style={{ display: "flex", flexDirection: "column", gap: "var(--spacing-100)" }}>
            {TYPES.map(([folder, classes, note]) => (
              <div key={folder}>
                <div className="t-caption-3" style={{ color: "var(--text-tertiary)", paddingBottom: "var(--spacing-50)" }}>{folder} — {note}</div>
                {classes.map((c) => (
                  <div key={c} style={{ display: "flex", alignItems: "baseline", gap: "var(--spacing-200)", padding: "var(--spacing-25) 0", borderBottom: "1px solid var(--border-primary)" }}>
                    <span className={c} style={{ minWidth: 220 }}>The quick brown fox jumps over the lazy dog</span>
                    <span className="t-caption-5" style={{ color: "var(--text-tertiary)", fontFamily: "var(--font-mono)" }}>.{c}</span>
                  </div>
                ))}
              </div>
            ))}
          </div>
        </section>

        <section className="card">
          <div className="card__header">
            <span className="t-title-3">Buttons — 5 types × 5 states</span>
            <span className="t-caption-5" style={{ color: "var(--text-tertiary)" }}>the state column is a live class, not a picture</span>
          </div>
          <div style={{ display: "grid", gridTemplateColumns: "120px repeat(5, auto)", gap: "var(--spacing-100)", alignItems: "center", justifyItems: "start" }}>
            <span />
            {STATES.map((s) => <span key={s} className="t-caption-3" style={{ color: "var(--text-tertiary)" }}>{s}</span>)}
            {BUTTON_TYPES.map(([label, cls]) => (
              <ButtonRow key={label} label={label} cls={cls} />
            ))}
          </div>
        </section>

        <section className="card">
          <div className="card__header"><span className="t-title-3">Icons, one stroke weight</span></div>
          <div style={{ display: "flex", gap: "var(--spacing-200)", flexWrap: "wrap", color: "var(--icon-secondary)" }}>
            {(["download", "pause", "play", "retry", "trash", "check", "x", "folder", "settings", "globe", "clock", "shield", "zap", "film", "music", "doc", "box", "app", "search", "bell", "gauge", "layers", "approve", "reject"] as IconName[]).map((n) => (
              <span key={n} title={n} style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: "var(--spacing-25)", width: 52 }}>
                <Icon name={n} size={20} />
                <span className="t-caption-5" style={{ color: "var(--text-tertiary)" }}>{n}</span>
              </span>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}

function ButtonRow({ label, cls }: { label: string; cls: string }) {
  return (
    <>
      <span className="t-caption-4" style={{ color: "var(--text-secondary)" }}>{label}</span>
      <button className={`${cls} t-button-sm`}>{label}</button>
      <button className={`${cls} t-button-sm`} style={{ background: "var(--action-primary-hover)" }}>{label}</button>
      <button className={`${cls} t-button-sm`} style={{ background: "var(--action-primary-click)", transform: "translateY(1px)" }}>{label}</button>
      <button className={`${cls} t-button-sm`} style={{ boxShadow: "0 0 0 2px var(--surface-primary), 0 0 0 4px var(--border-action-primary)" }}>{label}</button>
      <button className={`${cls} t-button-sm`} disabled>{label}</button>
    </>
  );
}
