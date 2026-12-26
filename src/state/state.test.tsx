import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { anime, episode, player } from "../test/fixtures";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

const { applyThemeAttributes, DEFAULT_SETTINGS, SettingsProvider, useSettings } = await import("./settings");
const { downloadedEpisodes } = await import("./downloads");
const { feedEpisodes, feedTeams } = await import("../pages/HomePage");

/** Consumer that exposes settings for assertions. */
function Probe(): React.ReactNode {
  const { settings, update } = useSettings();
  return (
    <button onClick={() => void update({ theme: "eyecare", waves: false })}>
      {settings.theme}/{String(settings.waves)}
    </button>
  );
}

describe("settings", () => {
  it("applies theme and motion attributes", () => {
    const el = document.createElement("div");
    applyThemeAttributes({ theme: "warm", reduceMotion: true }, el);
    expect(el.dataset["theme"]).toBe("warm");
    expect(el.dataset["motion"]).toBe("reduced");
  });

  it("updates optimistically and persists through the backend", async () => {
    invoke.mockImplementation(async (cmd: string, args?: { settings: unknown }) => (cmd === "settings_set" ? args?.settings : null));
    render(
      <SettingsProvider initial={DEFAULT_SETTINGS}>
        <Probe />
      </SettingsProvider>,
    );
    expect(screen.getByRole("button")).toHaveTextContent("dark/true");
    await userEvent.click(screen.getByRole("button"));
    expect(screen.getByRole("button")).toHaveTextContent("eyecare/false");
    expect(document.documentElement.dataset["theme"]).toBe("eyecare");
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("settings_set", { settings: expect.objectContaining({ theme: "eyecare", waves: false }) }));
  });

  it("uses the Rust connection default while settings load and honors the saved override", async () => {
    invoke.mockClear();
    let finish!: (value: typeof DEFAULT_SETTINGS) => void;
    const pending = new Promise<typeof DEFAULT_SETTINGS>((resolve) => { finish = resolve; });
    invoke.mockImplementation((cmd: string) => cmd === "settings_get" ? pending : Promise.resolve(null));

    function ConnectionProbe() {
      const { settings, ready } = useSettings();
      return <output aria-label="playback connection limit">{settings.connections}/{String(ready)}</output>;
    }

    render(<SettingsProvider><ConnectionProbe /></SettingsProvider>);
    // src-tauri/src/settings.rs: Settings::default().connections
    expect(screen.getByLabelText("playback connection limit")).toHaveTextContent("8/false");

    await act(async () => finish({ ...DEFAULT_SETTINGS, connections: 3 }));
    expect(screen.getByLabelText("playback connection limit")).toHaveTextContent("3/true");
    expect(invoke.mock.calls.some(([cmd]) => cmd === "settings_set")).toBe(false);
  });

  it("loads settings from the backend when no initial value is given", async () => {
    invoke.mockImplementation(async (cmd: string) => (cmd === "settings_get" ? { ...DEFAULT_SETTINGS, theme: "warm" } : null));
    render(
      <SettingsProvider>
        <Probe />
      </SettingsProvider>,
    );
    await act(async () => undefined);
    expect(screen.getByRole("button")).toHaveTextContent("warm/true");
  });
});

describe("feed helpers", () => {
  const item = anime({
    metadata: {
      last_item: null,
      latest_items: {
        count: 3,
        items: [
          episode({ id: 2, number: "2", players: [player({ translation_type: { id: 1, label: "Субтитры" }, team: { id: 1, name: "Subs", cover: null } })] }),
          episode({ id: 1, number: "1", players: [player({ team: { id: 2, name: "Voice", cover: null } })] }),
          episode({ id: 3, number: "1", players: [player({ team: { id: 2, name: "Voice", cover: null } })] }),
        ],
      },
    },
  });
  it("deduplicates episodes by number, sorts and filters by translation type", () => {
    expect(feedEpisodes(item, "all").map((e) => e.number)).toEqual(["1", "2"]);
    expect(feedEpisodes(item, "subs").map((e) => e.number)).toEqual(["2"]);
    expect(feedEpisodes(item, "voice").map((e) => e.number)).toEqual(["1"]);
    expect(feedTeams(item)).toEqual(["Subs", "Voice"]);
  });
});

describe("downloads", () => {
  it("indexes finished downloads by episode", () => {
    const base = { url: "u", animeId: 1, slugUrl: "s", title: "t", cover: null, episodeNumber: "1", team: "x", quality: 720, received: 0, total: 0, filePath: null, error: null, createdAt: 0 };
    const m = downloadedEpisodes([
      { ...base, id: "a", episodeId: 5, status: "done" },
      { ...base, id: "b", episodeId: 6, status: "downloading" },
    ]);
    expect([...m.keys()]).toEqual([5]);
  });
});
