/**
 * Root component: providers, glass shell (title bar + rail + waves) and routes.
 * @module App
 */
import { QueryClient, type Query } from "@tanstack/react-query";
import { createSyncStoragePersister } from "@tanstack/query-sync-storage-persister";
import { PersistQueryClientProvider } from "@tanstack/react-query-persist-client";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { lazy, Suspense, useEffect, useState, type ReactNode } from "react";
import { HashRouter, Route, Routes, useLocation, useNavigate } from "react-router-dom";
import { LoginDialog } from "./components/LoginDialog";
import { Rail } from "./components/Rail";
import { TitleBar } from "./components/TitleBar";
import { PageLoader, Splash } from "./components/Loader";
import { Ambient, WaveBackground } from "./components/WaveBackground";
import { Aurora, Particles } from "./components/Effects";
import { effectFor, themeById } from "./lib/themes";
import { initImageProxy } from "./lib/img";
import { AuthProvider } from "./state/auth";
import { useDownloads } from "./state/downloads";
import { autoScale, SettingsProvider, useSettings } from "./state/settings";
import { ToastProvider } from "./state/toast";
import { ContextMenuProvider } from "./state/contextMenu";
import { GlobalHotkeys } from "./components/GlobalHotkeys";

const HomePage = lazy(() => import("./pages/HomePage"));
const CatalogPage = lazy(() => import("./pages/CatalogPage"));
const TitlePage = lazy(() => import("./pages/TitlePage"));
const WatchPage = lazy(() => import("./pages/WatchPage"));
const ListsPage = lazy(() => import("./pages/ListsPage"));
const DownloadsPage = lazy(() => import("./pages/DownloadsPage"));
const SettingsPage = lazy(() => import("./pages/SettingsPage"));
const ClipsPage = lazy(() => import("./pages/ClipsPage"));
const MomentsPage = lazy(() => import("./pages/MomentsPage"));
const StatsPage = lazy(() => import("./pages/StatsPage"));

/** Shared query client: errors are not retried by React Query (the Rust client already retries). */
export const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: 0, refetchOnWindowFocus: false, staleTime: 60_000, gcTime: 24 * 3600_000 } },
});

/** Query families cached across restarts (lists render instantly, then refresh in the background). */
export const PERSISTED_QUERIES: ReadonlySet<string> = new Set(["latest", "title", "episodes", "constants", "relations", "similar", "folders", "history"]);

/**
 * Whether a query should be written to the persistent cache.
 * @param q Query.
 */
export function shouldPersist(q: Pick<Query, "queryKey" | "state">): boolean {
  return q.state.status === "success" && PERSISTED_QUERIES.has(String(q.queryKey[0]));
}

/** localStorage persister (throttled). */
const persister = createSyncStoragePersister({ storage: typeof window !== "undefined" ? window.localStorage : undefined, key: "anilib.query-cache", throttleTime: 3000 });

/**
 * Applies the interface scale as native webview zoom (crisp text, correct layout).
 * @param scale Zoom factor.
 */
function applyZoom(scale: number): void {
  try {
    void getCurrentWebview().setZoom(scale).catch(() => undefined);
  } catch {
    /* not running inside Tauri */
  }
}

/**
 * Shell with waves, title bar, rail and the routed page.
 */
function Shell(): ReactNode {
  const { settings, ready } = useSettings();
  const [booted, setBooted] = useState(false);
  // Splash stays until settings + image proxy are ready (and at least 900 ms for a smooth intro).
  useEffect(() => {
    let alive = true;
    const minDelay = new Promise((r) => window.setTimeout(r, 900));
    void Promise.all([initImageProxy(), minDelay]).then(() => alive && setBooted(true));
    return () => {
      alive = false;
    };
  }, []);
  const location = useLocation();
  const nav = useNavigate();
  // Interface scale: manual, or automatic for wide / ultra-wide windows.
  const [vw, setVw] = useState(() => window.screen?.availWidth || window.innerWidth);
  useEffect(() => {
    const onResize = (): void => setVw(window.screen?.availWidth || window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const scale = settings.uiScale || autoScale(vw);
  useEffect(() => applyZoom(scale), [scale]);
  // Start page (once, after settings load).
  const [startDone, setStartDone] = useState(false);
  useEffect(() => {
    if (!ready || startDone) return;
    setStartDone(true);
    if (location.pathname === "/" && settings.startPage !== "home") void nav(`/${settings.startPage}`, { replace: true });
  }, [ready, startDone, location.pathname, settings.startPage, nav]);
  const downloads = useDownloads();
  const active = downloads.filter((d) => d.status === "downloading" || d.status === "queued").length;
  const watching = location.pathname.startsWith("/watch");
  return (
    <div className="app">
      <Ambient />
      {(() => {
        const theme = themeById(settings.theme);
        const fx = settings.waves ? effectFor(theme, settings.effect) : "none";
        const still = watching || settings.reduceMotion || settings.animations === "none";
        if (fx === "waves") return <WaveBackground theme={theme.id} intensity={settings.waveIntensity} enabled paused={still} />;
        if (fx === "aurora") return <Aurora paused={still} />;
        if (fx === "none") return null;
        return <Particles kind={fx} color={fx === "petals" ? theme.accent[0] : fx === "sparks" ? theme.accent[1] : theme.text[0]} paused={still} />;
      })()}
      <TitleBar />
      <div className="shell">
        <Rail activeDownloads={active} />
        <main className="page" id="page">
          <div className="page-inner page-enter" key={location.pathname}>
            <Suspense fallback={<PageLoader />}>
              <Routes>
                <Route path="/" element={<HomePage />} />
                <Route path="/catalog" element={<CatalogPage />} />
                <Route path="/title/:slug" element={<TitlePage />} />
                <Route path="/watch/:slug/:episodeId" element={<WatchPage />} />
                <Route path="/lists" element={<ListsPage />} />
                <Route path="/downloads" element={<DownloadsPage />} />
                <Route path="/settings" element={<SettingsPage />} />
                <Route path="/clips" element={<ClipsPage />} />
                <Route path="/moments" element={<MomentsPage />} />
                <Route path="/stats" element={<StatsPage />} />
              </Routes>
            </Suspense>
          </div>
        </main>
      </div>
      <GlobalHotkeys />
      <LoginDialog />
      <Splash done={booted && ready} />
    </div>
  );
}

/**
 * Application root.
 */
export function App(): ReactNode {
  return (
    <PersistQueryClientProvider
      client={queryClient}
      persistOptions={{ persister, maxAge: 7 * 24 * 3600_000, buster: "v3", dehydrateOptions: { shouldDehydrateQuery: shouldPersist } }}
    >
      <SettingsProvider>
        <ToastProvider>
          <AuthProvider>
            <ContextMenuProvider>
              <HashRouter>
                <Shell />
              </HashRouter>
            </ContextMenuProvider>
          </AuthProvider>
        </ToastProvider>
      </SettingsProvider>
    </PersistQueryClientProvider>
  );
}
