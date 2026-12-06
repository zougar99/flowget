import { useEffect } from "react";
import { useStore } from "../lib/store";
import { Icon, type IconName } from "./Icons";

const ICON: Record<string, IconName> = { ok: "check", warn: "bell", error: "reject", info: "globe" };

export function Toasts() {
  const { state, set } = useStore();
  const last = state.toasts[state.toasts.length - 1];

  useEffect(() => {
    if (!last) return;
    const t = setTimeout(() => {
      set((s) => ({ ...s, toasts: s.toasts.filter((x) => x.id !== last.id) }));
    }, 4200);
    return () => clearTimeout(t);
  }, [last, set]);

  return (
    <div className="toasts" aria-live="polite">
      {state.toasts.slice(-3).map((t) => (
        <div key={t.id} className={`toast toast--${t.level}`} role="status">
          <span className="toast__icon">
            <Icon name={ICON[t.level] ?? "globe"} size={16} />
          </span>
          <span className="t-body-6">{t.message}</span>
        </div>
      ))}
    </div>
  );
}
