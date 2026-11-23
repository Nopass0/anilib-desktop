/**
 * Render helper with all providers (router, query client, settings, toasts, auth).
 * The backend is mocked by the caller via `vi.mock("@tauri-apps/api/core")`.
 * @module test/render
 */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, type RenderResult } from "@testing-library/react";
import type { ReactElement } from "react";
import { MemoryRouter } from "react-router-dom";
import { AuthProvider } from "../state/auth";
import { DEFAULT_SETTINGS, SettingsProvider } from "../state/settings";
import { ToastProvider } from "../state/toast";
import type { Settings } from "../lib/types";

/**
 * Renders `ui` inside the app providers.
 * @param ui Element.
 * @param opts.route Initial route.
 * @param opts.settings Preset settings.
 */
export function renderApp(ui: ReactElement, opts: { route?: string; settings?: Settings } = {}): RenderResult {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <SettingsProvider initial={opts.settings ?? DEFAULT_SETTINGS}>
        <ToastProvider>
          <AuthProvider>
            <MemoryRouter initialEntries={[opts.route ?? "/"]}>{ui}</MemoryRouter>
          </AuthProvider>
        </ToastProvider>
      </SettingsProvider>
    </QueryClientProvider>,
  );
}
