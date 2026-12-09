/**
 * Theme picker: each theme is shown as a miniature of the real interface (title bar, cards,
 * ambient light and accent), so the choice is visual rather than abstract.
 * @module components/ThemePicker
 */
import { Dices, Palette } from "lucide-react";
import { useState, type ReactNode } from "react";
import { buildCustomTheme, customThemeId, parseCustomTheme, randomThemeId, THEME_DEFS, themeById, type ThemeDef, type ThemeEffect } from "../lib/themes";
import type { Theme } from "../lib/types";
import { useSettings } from "../state/settings";
import { Menu } from "./ui";

/** Preview data of a theme. */
export interface ThemeInfo {
  id: Theme;
  name: string;
  desc: string;
  bg: string;
  glow: [string, string];
  grad: string;
}

/**
 * Preview info of a theme definition.
 * @param t Theme definition.
 */
export function themeInfo(t: ThemeDef): ThemeInfo {
  return { id: t.id, name: t.name, desc: t.desc, bg: t.bg, glow: [t.ambient[0], t.ambient[1]], grad: `linear-gradient(90deg, ${t.accent.join(", ")})` };
}

/** All themes in display order (from the registry). */
export const THEMES: readonly ThemeInfo[] = THEME_DEFS.map(themeInfo);

/** Effect labels. */
export const EFFECT_LABELS: ReadonlyArray<[ThemeEffect, string]> = [
  ["waves", "Волны"],
  ["petals", "Лепестки"],
  ["snow", "Снег"],
  ["sparks", "Искры"],
  ["stars", "Звёзды"],
  ["aurora", "Сияние"],
  ["none", "Без эффекта"],
];

/**
 * Editor of the user's own theme: accent + background colour and an effect. Changes apply live.
 * @param props.theme Current theme id.
 * @param props.onChange Called with the new theme id.
 */
export function CustomThemeEditor({ theme, onChange }: { theme: string; onChange: (id: string) => void }): ReactNode {
  const cur = parseCustomTheme(theme);
  const base = themeById(theme);
  const [accent, setAccent] = useState(cur?.accent ?? base.accent[0]);
  const [bg, setBg] = useState(cur?.bg ?? base.bg);
  const [fx, setFx] = useState<ThemeEffect>(cur?.effect ?? "waves");
  const apply = (a: string, b: string, e: ThemeEffect): void => onChange(customThemeId(a, b, e));
  const preview = themeInfo(buildCustomTheme(accent, bg, fx));
  return (
    <div className="custom-theme">
      <ThemeMock t={preview} height={70} />
      <div className="custom-theme-controls">
        <label className="color-field">
          <input type="color" aria-label="Цвет акцента" value={accent} onChange={(e) => (setAccent(e.target.value), apply(e.target.value, bg, fx))} />
          <span>Акцент</span>
        </label>
        <label className="color-field">
          <input type="color" aria-label="Цвет фона" value={bg} onChange={(e) => (setBg(e.target.value), apply(accent, e.target.value, fx))} />
          <span>Фон</span>
        </label>
        <select className="select" aria-label="Эффект своей темы" value={fx} onChange={(e) => {
          const v = e.target.value as ThemeEffect;
          setFx(v);
          apply(accent, bg, v);
        }}>
          {EFFECT_LABELS.map(([v, l]) => (
            <option key={v} value={v}>{l}</option>
          ))}
        </select>
      </div>
    </div>
  );
}

/**
 * Miniature UI mock of a theme.
 * @param props.t Theme info.
 * @param props.height Optional height override.
 */
export function ThemeMock({ t, height }: { t: ThemeInfo; height?: number }): ReactNode {
  return (
    <span className="theme-mock" style={{ background: t.bg, height }} aria-hidden>
      <i className="glow" style={{ width: 60, height: 60, left: -14, top: -20, background: t.glow[0], opacity: 0.5 }} />
      <i className="glow" style={{ width: 54, height: 54, right: -16, bottom: -18, background: t.glow[1], opacity: 0.35 }} />
      <span className="bar" />
      <span className="cards">
        <i />
        <i />
        <i />
        <i />
      </span>
      <span className="pill" style={{ background: t.grad }} />
    </span>
  );
}

/** Kept for settings page compatibility: a mock that fills its parent. */
export const ThemeSwatch = ThemeMock;

/**
 * Title-bar theme picker.
 */
export function ThemePicker(): ReactNode {
  const { settings, update } = useSettings();
  return (
    <Menu
      align="right"
      trigger={(toggle) => (
        <button className="btn ghost sm theme-trigger" aria-label="Выбрать тему" title="Тема оформления" onClick={toggle}>
          <i style={{ background: themeInfo(themeById(settings.theme)).grad, width: 14, height: 14 }} />
        </button>
      )}
    >
      {(close) => (
        <div role="radiogroup" aria-label="Тема">
          <div className="row" style={{ gap: 6, padding: "0 6px" }}>
            <div className="menu-label" style={{ flex: 1, padding: 0 }}>Тема оформления</div>
            <button className="btn ghost sm" title="Случайная тема (Ctrl+Shift+T)" onClick={() => void update({ theme: randomThemeId(settings.theme) })}>
              <Dices size={14} /> Случайная
            </button>
          </div>
          <div className="theme-tiles">
            {THEMES.map((t) => (
              <button
                key={t.id}
                role="radio"
                aria-checked={settings.theme === t.id}
                aria-label={t.name}
                className="theme-tile"
                onClick={() => {
                  void update({ theme: t.id });
                  close();
                }}
              >
                <ThemeMock t={t} />
                <span>{t.name}</span>
              </button>
            ))}
          </div>
          <div className="menu-label" style={{ display: "flex", alignItems: "center", gap: 6 }}>
            <Palette size={13} /> Своя тема
          </div>
          <div style={{ padding: "0 6px 6px" }}>
            <CustomThemeEditor theme={settings.theme} onChange={(id) => void update({ theme: id })} />
          </div>
        </div>
      )}
    </Menu>
  );
}
