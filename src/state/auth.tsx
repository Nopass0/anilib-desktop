/**
 * Auth context: current user, login (official page in a separate window), token import, logout.
 * @module state/auth
 */
import { useQueryClient } from "@tanstack/react-query";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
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
  /** Imports a temporary session. @param json Raw bearer or JSON. @returns The verified user. */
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
  const generation = useRef(0);
  const lastIdentity = useRef<number | null>(null);

  const applyIdentity = useCallback((next: User | null, refresh = false) => {
    generation.current++;
    setUser(next);
    if (refresh || lastIdentity.current !== (next?.id ?? null)) {
      lastIdentity.current = next?.id ?? null;
      void qc.resetQueries();
    }
  }, [qc]);

  useEffect(() => {
    let alive = true;
    const initialGeneration = generation.current;
    ipc
      .authStatus()
      .then((u) => {
        if (alive && generation.current === initialGeneration) applyIdentity(u);
      })
      .catch(() => undefined)
      .finally(() => alive && setLoading(false));
    const unlisten = onBackend("auth://changed", (u) => {
      applyIdentity(u);
    }).catch(() => () => undefined);
    return () => {
      alive = false;
      void unlisten.then((f) => f());
    };
  }, [applyIdentity]);

  const login = useCallback(async () => {
    try {
      const u = await ipc.authLogin();
      applyIdentity(u);
      setDialogOpen(false);
      return u;
    } catch (e) {
      throw toAppError(e);
    }
  }, [applyIdentity]);

  const importToken = useCallback(
    async (json: string) => {
      const u = await ipc.authImport(json);
      applyIdentity(u, true);
      setDialogOpen(false);
      return u;
    },
    [applyIdentity],
  );

  const logout = useCallback(async () => {
    await ipc.authLogout();
    applyIdentity(null);
  }, [applyIdentity]);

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
