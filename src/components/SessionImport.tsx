import { FileJson, KeyRound, Loader2 } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";
import { useAuth } from "../state/auth";
import { useToast } from "../state/toast";
import { toAppError } from "../lib/ipc";

/** Match the backend's UTF-8 input limit before reading a file or invoking IPC. */
const MAX_SESSION_BYTES = 64 * 1024;

export function SessionImport({ disabled, onBusy }: { disabled: boolean; onBusy: (busy: boolean) => void }): ReactNode {
  const { importToken } = useAuth();
  const toast = useToast();
  const [open, setOpen] = useState(false);
  const pending = useRef(false);
  const field = useRef<HTMLInputElement>(null);
  const pasted = useRef<string | null>(null);
  const hint = useId();

  const submit = async (source: string | File): Promise<void> => {
    if (disabled || pending.current) return;
    pending.current = true;
    onBusy(true);
    if (field.current) field.current.value = "";
    pasted.current = null;
    try {
      const bytes = typeof source === "string" ? new TextEncoder().encode(source).length : source.size;
      if (bytes > MAX_SESSION_BYTES) {
        toast.show("JSON или токен больше 64 КБ", "error");
        return;
      }
      const input = typeof source === "string" ? source : await source.text();
      if (!input.trim()) return;
      const user = await importToken(input);
      toast.show(`Вход выполнен: ${user.username}`, "success");
      setOpen(false);
    } catch (error) {
      toast.show(toAppError(error).message, "error");
    } finally {
      pending.current = false;
      onBusy(false);
    }
  };

  return (
    <div className="stack" style={{ gap: 8 }}>
      <div className="row">
        <label className="btn sm" style={{ cursor: disabled ? "default" : "pointer" }}>
          <FileJson size={14} /> Импорт auth.json
          <input
            type="file"
            accept=".json,application/json"
            hidden
            disabled={disabled}
            aria-label="Файл auth.json"
            onChange={(event) => {
              const file = event.currentTarget.files?.[0];
              event.currentTarget.value = "";
              if (file) void submit(file);
            }}
          />
        </label>
        <button type="button" className="btn ghost sm" disabled={disabled} aria-expanded={open} onClick={() => { pasted.current = null; setOpen((value) => !value); }}>
          <KeyRound size={14} /> Вставить токен или JSON
        </button>
      </div>
      <div id={hint} className="setting-desc">
        Импорт действует до выхода, закрытия приложения или истечения токена. Токен не сохраняется и не обновляется. Никому его не отправляйте.
      </div>
      {open && (
        <form className="stack" style={{ gap: 8 }} onSubmit={(event) => {
          event.preventDefault();
          if (field.current) void submit(pasted.current ?? field.current.value);
        }}>
          <input
            className="input"
            ref={field}
            type="password"
            autoComplete="off"
            spellCheck={false}
            maxLength={MAX_SESSION_BYTES}
            disabled={disabled}
            placeholder='Токен доступа или {"token":{"access_token":"…"}}'
            aria-label="Токен доступа или JSON сессии"
            aria-describedby={hint}
            onChange={() => { pasted.current = null; }}
            onPaste={(event) => {
              // Preserve multiline JSON when the password field masks the text.
              event.preventDefault();
              pasted.current = event.clipboardData.getData("text");
              event.currentTarget.value = pasted.current.slice(0, MAX_SESSION_BYTES).replace(/[\r\n]/g, " ");
            }}
          />
          <button type="submit" className="btn sm" disabled={disabled}>Импортировать и проверить профиль</button>
        </form>
      )}
      {disabled && pending.current && <span role="status"><Loader2 size={14} className="spin" /> Проверяем профиль AniLib…</span>}
    </div>
  );
}
