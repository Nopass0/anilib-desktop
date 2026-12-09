/**
 * Lightweight toast notifications.
 * @module state/toast
 */
import { AlertTriangle, CheckCircle2, Info, X } from "lucide-react";
import { createContext, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from "react";

/** Toast kind. */
export type ToastKind = "info" | "success" | "error";

/** Toast shown on screen. */
interface ToastItem {
  id: number;
  kind: ToastKind;
  text: string;
}

/** Context API. */
interface ToastApi {
  /**
   * Shows a toast.
   * @param text Message.
   * @param kind Kind (default `info`).
   */
  show: (text: string, kind?: ToastKind) => void;
}

const ToastContext = createContext<ToastApi>({ show: () => undefined });

/**
 * Provider rendering the toast stack.
 * @param props.children App tree.
 */
export function ToastProvider({ children }: { children: ReactNode }): ReactNode {
  const [items, setItems] = useState<ToastItem[]>([]);
  const seq = useRef(0);

  const dismiss = useCallback((id: number) => setItems((xs) => xs.filter((x) => x.id !== id)), []);
  const show = useCallback(
    (text: string, kind: ToastKind = "info") => {
      const id = ++seq.current;
      setItems((xs) => [...xs.slice(-3), { id, kind, text }]);
      window.setTimeout(() => dismiss(id), kind === "error" ? 6000 : 3500);
    },
    [dismiss],
  );
  const api = useMemo(() => ({ show }), [show]);

  return (
    <ToastContext.Provider value={api}>
      {children}
      <div className="toasts" role="status" aria-live="polite">
        {items.map((t) => (
          <div key={t.id} className={`toast glass-strong ${t.kind}`}>
            {t.kind === "success" ? <CheckCircle2 size={18} /> : t.kind === "error" ? <AlertTriangle size={18} /> : <Info size={18} />}
            <div style={{ flex: 1, userSelect: "text" }}>{t.text}</div>
            <button className="btn ghost icon-btn sm" aria-label="Закрыть" onClick={() => dismiss(t.id)}>
              <X size={14} />
            </button>
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}

/** @returns Toast API. */
export function useToast(): ToastApi {
  return useContext(ToastContext);
}
