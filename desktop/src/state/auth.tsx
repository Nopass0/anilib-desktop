/**
 * Auth context: current user, login (official page in a separate window), token import, logout.
 * @module state/auth
 */
import { useQueryClient } from "@tanstack/react-query";
import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { onBackend } from "../lib/events";
import { ipc, toAppError } from "../lib/ipc";
import type { User } from "../lib/types";

/** Context value. */
export interface AuthContextValue {
  /** Logged-in user (`null` when anonymous). */
  user: User | null;
  /** Initial status check is running. */
  loading: boolean;
  /** Login dialog visibility. */
  dialogOpen: boolean;
  /** Opens/closes the login dialog. */
  setDialogOpen: (open: boolean) => void;
  /** Starts the OAuth login window. @returns The user. */
  login: () => Promise<User>;
  /** Imports a token JSON. @param json Raw JSON. @returns The user. */
  importToken: (json: string) => Promise<User>;
  /** Logs out. */
  logout: () => Promise<void>;
}

const AuthContext = createContext<AuthContextValue | null>(null);

/**
 * Provider.
 * @param props.children App tree.
 */
export function AuthProvider({ children }: { children: ReactNode }): ReactNode {
  const [user, setUser] = useState<User | null>(null);
  const [loading, setLoading] = useState(true);
  const [dialogOpen, setDialogOpen] = useState(false);
  const qc = useQueryClient();

  useEffect(() => {
    let alive = true;
    ipc
      .authStatus()
      .then((u) => alive && setUser(u))
      .catch(() => undefined)
      .finally(() => alive && setLoading(false));
    const unlisten = onBackend("auth://changed", (u) => {
      setUser(u);
      void qc.invalidateQueries();
    }).catch(() => () => undefined);
    return () => {
      alive = false;
      void unlisten.then((f) => f());
    };
  }, [qc]);

  const login = useCallback(async () => {
    try {
      const u = await ipc.authLogin();
      setUser(u);
      setDialogOpen(false);
      await qc.invalidateQueries();
      return u;
    } catch (e) {
      throw toAppError(e);
    }
  }, [qc]);

  const importToken = useCallback(
    async (json: string) => {
      const u = await ipc.authImport(json);
      setUser(u);
      setDialogOpen(false);
      await qc.invalidateQueries();
      return u;
    },
    [qc],
  );

  const logout = useCallback(async () => {
    await ipc.authLogout();
    setUser(null);
    qc.clear();
  }, [qc]);

  const value = useMemo(
    () => ({ user, loading, dialogOpen, setDialogOpen, login, importToken, logout }),
    [user, loading, dialogOpen, login, importToken, logout],
  );
  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

/**
 * Reads the auth context.
 * @throws {Error} outside of {@link AuthProvider}.
 */
export function useAuth(): AuthContextValue {
  const v = useContext(AuthContext);
  if (!v) throw new Error("useAuth must be used inside <AuthProvider>");
  return v;
}
