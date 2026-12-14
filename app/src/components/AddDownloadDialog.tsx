import { useEffect, useRef, useState, type FormEvent } from "react";
import { api } from "../lib/api";
import { useStore } from "../lib/store";
import { Icon } from "./Icons";

export function AddDownloadDialog({ onClose }: { onClose: () => void }) {
  const { set } = useStore();
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const urlRef = useRef<HTMLInputElement>(null);
  const dialogRef = useRef<HTMLElement>(null);
  const returnFocusRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    returnFocusRef.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    urlRef.current?.focus();
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
        return;
      }
      if (event.key !== "Tab") return;
      const focusable = dialogRef.current?.querySelectorAll<HTMLElement>(
        'button:not(:disabled), input:not(:disabled), [href], [tabindex]:not([tabindex="-1"])',
      );
      if (!focusable?.length) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      returnFocusRef.current?.focus();
    };
  }, [onClose]);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError("");
    let parsed: URL;
    try {
      parsed = new URL(url.trim());
    } catch {
      setError("Enter a valid web address.");
      return;
    }
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
      setError("Only HTTP and HTTPS addresses are supported.");
      return;
    }

    setSaving(true);
    try {
      const download = await api.addDownload(parsed.href, name.trim() || undefined);
      set((state) => ({
        ...state,
        downloads: [download, ...state.downloads.filter((item) => item.id !== download.id)],
        view: { kind: "queued" },
        toasts: [...state.toasts, { id: Date.now(), level: "ok", message: `${download.name} added to the queue` }],
      }));
      onClose();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="dialog-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
      <section ref={dialogRef} className="dialog card" role="dialog" aria-modal="true" aria-labelledby="add-download-title">
        <header className="dialog__header">
          <div>
            <h2 id="add-download-title" className="t-title-2">Add a download</h2>
            <p className="t-body-6">Paste a direct HTTP or HTTPS link. You can start it from the queue.</p>
          </div>
          <button type="button" className="btn btn--icon" aria-label="Close" onClick={onClose}>
            <Icon name="x" size={16} />
          </button>
        </header>
        <form onSubmit={(event) => void submit(event)}>
          <label className="dialog__field">
            <span className="field__label t-title-3">Download URL</span>
            <input
              ref={urlRef}
              className="dialog__input t-body-6"
              type="url"
              aria-label="Download URL"
              inputMode="url"
              autoComplete="url"
              placeholder="https://example.com/file.zip"
              value={url}
              required
              onChange={(event) => setUrl(event.target.value)}
              aria-invalid={Boolean(error)}
              aria-describedby={error ? "add-download-error" : "add-download-hint"}
            />
            <span id="add-download-hint" className="field__hint t-caption-5">Links are added to your queue; nothing starts until you choose Start.</span>
          </label>
          <label className="dialog__field">
            <span className="field__label t-title-3">File name <span className="field__hint">(optional)</span></span>
            <input
              className="dialog__input t-body-6"
              type="text"
              maxLength={240}
              placeholder="Use the name from the link"
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          {error ? <p className="dialog__error t-caption-4" id="add-download-error" role="alert">{error}</p> : null}
          <footer className="dialog__actions">
            <button type="button" className="btn btn--tertiary t-button-sm" onClick={onClose}>Cancel</button>
            <button type="submit" className="btn btn--primary t-button-sm" disabled={saving || !url.trim()}>
              <Icon name="download" size={14} /> {saving ? "Adding…" : "Add to queue"}
            </button>
          </footer>
        </form>
      </section>
    </div>
  );
}
