/**
 * Login dialog: official OAuth login in a separate window (recommended) or token import.
 * @module components/LoginDialog
 */
import { FileJson, KeyRound, Loader2, LogIn } from "lucide-react";
import { useState, type ReactNode } from "react";
import { toAppError } from "../lib/ipc";
import { useAuth } from "../state/auth";
import { useToast } from "../state/toast";
import { Modal } from "./ui";

/**
 * Dialog component (visibility comes from the auth context).
 */
export function LoginDialog(): ReactNode {
  const { dialogOpen, setDialogOpen, login, importToken } = useAuth();
  const toast = useToast();
  const [busy, setBusy] = useState<"login" | "import" | null>(null);
  const [showImport, setShowImport] = useState(false);
  const [json, setJson] = useState("");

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

  /**
   * Imports a token JSON (pasted text or file contents).
   * @param text Raw JSON; defaults to the textarea value.
   */
  const doImport = async (text: string = json): Promise<void> => {
    setBusy("import");
    try {
      const u = await importToken(text);
      toast.show(`Вход выполнен: ${u.username}`, "success");
      setJson("");
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    } finally {
      setBusy(null);
    }
  };

  return (
    <Modal open={dialogOpen} onClose={() => setDialogOpen(false)} title="Вход в AniLib">
      <div className="stack" style={{ gap: 14 }}>
        <p className="muted" style={{ margin: 0 }}>
          Откроется официальная страница входа. Пароль вводится только там — приложение получает лишь токен доступа и хранит его локально.
        </p>
        <button className="btn primary" disabled={busy !== null} onClick={() => void doLogin()}>
          {busy === "login" ? <Loader2 size={16} className="spin" /> : <LogIn size={16} />}
          {busy === "login" ? "Ожидаю вход в открывшемся окне…" : "Войти через аккаунт AniLib"}
        </button>
        <div className="row">
          <label className="btn sm" style={{ cursor: "pointer" }}>
            <FileJson size={14} /> Импорт auth.json
            <input
              type="file"
              accept=".json,application/json"
              hidden
              aria-label="Файл auth.json"
              onChange={(e) => {
                const f = e.target.files?.[0];
                e.target.value = "";
                if (f) void f.text().then((t) => doImport(t));
              }}
            />
          </label>
          <button className="btn ghost sm" onClick={() => setShowImport((v) => !v)}>
            <KeyRound size={14} /> Вставить токен
          </button>
        </div>
        {showImport && (
          <div className="stack">
            <div className="setting-desc">
              На сайте откройте консоль (F12) и выполните <span className="code">copy(localStorage.getItem("auth"))</span>, затем вставьте результат сюда.
            </div>
            <textarea className="input" rows={5} value={json} onChange={(e) => setJson(e.target.value)} placeholder='{"token":{"access_token":"…"}}' aria-label="JSON токена" />
            <button className="btn" disabled={!json.trim() || busy !== null} onClick={() => void doImport(json)}>
              {busy === "import" ? <Loader2 size={16} className="spin" /> : null} Импортировать
            </button>
          </div>
        )}
      </div>
    </Modal>
  );
}
