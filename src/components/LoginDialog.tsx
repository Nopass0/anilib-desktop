/**
 * Login dialog: official OAuth login in a separate window (recommended) or token import.
 * @module components/LoginDialog
 */
import { Loader2, LogIn } from "lucide-react";
import { useState, type ReactNode } from "react";
import { toAppError } from "../lib/ipc";
import { useAuth } from "../state/auth";
import { useToast } from "../state/toast";
import { Modal } from "./ui";
import { SessionImport } from "./SessionImport";

/**
 * Dialog component (visibility comes from the auth context).
 */
export function LoginDialog(): ReactNode {
  const { dialogOpen, setDialogOpen, login } = useAuth();
  const toast = useToast();
  const [busy, setBusy] = useState<"login" | "import" | null>(null);

  /** Runs the OAuth window flow. */
  const doLogin = async (): Promise<void> => {
    setBusy("login");
    try {
      const u = await login();
      toast.show(`Добро пожаловать, ${u.username}!`, "success");
    } catch (e) {
      const err = toAppError(e);
      if (err.kind !== "cancelled") toast.show(err.message, "error");
    } finally {
      setBusy(null);
    }
  };

  return (
    <Modal open={dialogOpen} onClose={() => { if (!busy) setDialogOpen(false); }} title="Вход в AniLib">
      <div className="stack" style={{ gap: 14 }}>
        <p className="muted" style={{ margin: 0 }}>
          Откроется официальная страница входа. Пароль вводится только там — приложение получает лишь токен доступа и хранит его локально.
        </p>
        <button className="btn primary" disabled={busy !== null} onClick={() => void doLogin()}>
          {busy === "login" ? <Loader2 size={16} className="spin" /> : <LogIn size={16} />}
          {busy === "login" ? "Ожидаю вход в открывшемся окне…" : "Войти через аккаунт AniLib"}
        </button>
        {dialogOpen && <SessionImport disabled={busy !== null} onBusy={(value) => setBusy(value ? "import" : null)} />}
      </div>
    </Modal>
  );
}
