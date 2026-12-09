import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { THEME_DEFS } from "../lib/themes";
import { DEFAULT_SETTINGS } from "../state/settings";
import { renderApp } from "../test/render";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => undefined }));

const { OnboardingWizard } = await import("./OnboardingWizard");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string, args?: { settings?: unknown }) => {
    if (cmd === "auth_status") return null;
    if (cmd === "mt_status") {
      return {
        models: [],
        ready: false,
        depthReady: false,
        mogeReady: false,
        triposrReady: false,
        upscaleReady: false,
        decideReady: false,
        computeBackend: "CPU",
        downloading: false,
      };
    }
    if (cmd === "settings_set") return args?.settings ?? DEFAULT_SETTINGS;
    return null;
  });
});

describe("themes count", () => {
  it("contains 40 unique built-in themes", () => {
    expect(THEME_DEFS.length).toBe(40);
    expect(new Set(THEME_DEFS.map((t) => t.id)).size).toBe(40);
  });
});

describe("OnboardingWizard", () => {
  it("walks through welcome, theme, auth, AI/3D preview and persists onboardingCompleted", async () => {
    renderApp(<OnboardingWizard />, {
      settings: { ...DEFAULT_SETTINGS, onboardingCompleted: false },
    });

    expect(await screen.findByText("Добро пожаловать в AniLib")).toBeInTheDocument();

    // Step 2: Theme
    await userEvent.click(screen.getByRole("button", { name: /Далее/ }));
    expect(screen.getByText("Выберите атмосферу интерфейса")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("radio", { name: "Киото" }));
    expect(document.documentElement.dataset["theme"]).toBe("kyoto");

    // Step 3: Auth
    await userEvent.click(screen.getByRole("button", { name: /Далее/ }));
    expect(screen.getByText("Авторизация в AniLib")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Войти через аккаунт AniLib/ })).toBeInTheDocument();

    // Step 4: AI & Interactive 3D
    await userEvent.click(screen.getByRole("button", { name: /Далее/ }));
    expect(screen.getByText("Живое 3D-превью")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("switch", { name: "Сакуга в мастере" }));

    // Step 5: Done & Finish
    await userEvent.click(screen.getByRole("button", { name: /Далее/ }));
    expect(screen.getByText("Всё готово к просмотру!")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /Начать просмотр/ }));

    await waitFor(
      () =>
        expect(invoke).toHaveBeenCalledWith("settings_set", {
          settings: expect.objectContaining({
            theme: "kyoto",
            onboardingCompleted: true,
            sakuga: expect.objectContaining({ enabled: true }),
          }),
        }),
      { timeout: 2000 },
    );
  });
});
