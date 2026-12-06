import { useEffect } from "react";
import { useStore } from "../lib/store";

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
    <div style={{ position: "fixed", right: 18, bottom: 40, display: "flex", flexDirection: "column", gap: 8, zIndex: 50 }}>
      {state.toasts.slice(-3).map((t) => (
        <div
          key={t.id}
          role="status"
          style={{
            display: "flex",
            alignItems: "center",
            gap: 9,
            padding: "9px 13px",
            borderRadius: 10,
            background: "var(--surface-raised)",
            border: "1px solid var(--border)",
            borderLeft: `3px solid var(--${t.level === "ok" ? "ok" : t.level === "warn" ? "warn" : t.level === "error" ? "danger" : "info"})`,
            boxShadow: "var(--shadow-2)",
            fontSize: "var(--text-sm)",
            maxWidth: 420,
            animation: "toast-in var(--dur-base) var(--ease-out)",
          }}
        >
          {t.message}
        </div>
      ))}
      <style>{`@keyframes toast-in { from { opacity: 0; transform: translateY(6px); } }`}</style>
    </div>
  );
}
