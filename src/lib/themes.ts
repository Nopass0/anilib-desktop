/**
 * Theme registry: every theme is a palette plus a default background effect. The active theme is
 * applied as CSS custom properties on `<html>` (see {@link themeVars}), so adding a theme is just
 * adding an entry here.
 * @module themes
 */

/** Background effect kinds. */
export type ThemeEffect = "waves" | "petals" | "snow" | "sparks" | "stars" | "aurora" | "none";

/** Theme definition. */
export interface ThemeDef {
  id: string;
  name: string;
  desc: string;
  /** Page background. */
  bg: string;
  /** Raised surfaces (panels). */
  surface: string;
  /** Text colours. */
  text: [string, string, string];
  /** Accent colours (gradient stops). */
  accent: [string, string, string];
  /** Text on accent. */
  onAccent: string;
  /** Ambient light colours. */
  ambient: [string, string, string];
  effect: ThemeEffect;
  /** Wave ribbon colour pairs. */
  waves: Array<[string, string]>;
  /** Image tint filter (eye care). */
  imgFilter?: string;
}

/** All themes, display order. */
export const THEME_DEFS: readonly ThemeDef[] = [
  { id: "dark", name: "Графит", desc: "Строгая тёмная", bg: "#1f1f1f", surface: "#262628", text: ["#f4f4f5", "#a9a9ae", "#6c6c72"], accent: ["#9a96ff", "#c497ff", "#ff9fcb"], onAccent: "#141320", ambient: ["#7a74ff", "#d478ff", "#5ac8ff"], effect: "waves", waves: [["#9a96ff", "#ff9fcb"], ["#7fd4ff", "#9a96ff"], ["#c497ff", "#7fd4ff"]] },
  { id: "warm", name: "Тёплая", desc: "Мягкие тёплые тона", bg: "#201d1b", surface: "#29241f", text: ["#f7f0ea", "#c2b2a6", "#85766b"], accent: ["#ffc58a", "#ff9d84", "#ff7f9d"], onAccent: "#241409", ambient: ["#ff965a", "#ff6e78", "#ffd282"], effect: "waves", waves: [["#ffc58a", "#ff7f9d"], ["#ff9d84", "#ffd38a"], ["#ff8f8f", "#ffc58a"]] },
  { id: "eyecare", name: "Бережная", desc: "Меньше синего света", bg: "#1e1d1a", surface: "#26251f", text: ["#e8e0d0", "#ada591", "#77705f"], accent: ["#e2c28a", "#cdb98a", "#b8c08e"], onAccent: "#1d170c", ambient: ["#d9b77e", "#b8c08e", "#c9a07a"], effect: "none", waves: [["#e2c28a", "#b8c08e"], ["#cdb98a", "#c9a07a"], ["#b8c08e", "#e2c28a"]], imgFilter: "sepia(0.12) saturate(0.85) brightness(0.93)" },
  { id: "midnight", name: "Полночь", desc: "Глубокий синий, снег", bg: "#11141b", surface: "#181d28", text: ["#eef3fb", "#a3aec2", "#66718a"], accent: ["#5ec8ff", "#6f7cff", "#3fe0d0"], onAccent: "#06121c", ambient: ["#3f8cff", "#2fd6c8", "#6f7cff"], effect: "snow", waves: [["#5ec8ff", "#6f7cff"], ["#3fe0d0", "#5ec8ff"], ["#8a7dff", "#3fe0d0"]] },
  { id: "sakura", name: "Сакура", desc: "Розовая, лепестки", bg: "#201a1e", surface: "#2a2228", text: ["#fbf1f5", "#c9b0bb", "#8a7380"], accent: ["#ffb3cf", "#ff8fb1", "#d59bff"], onAccent: "#2a0f1a", ambient: ["#ff8fb1", "#d59bff", "#ffc7a8"], effect: "petals", waves: [["#ffb3cf", "#ff8fb1"], ["#ffd1e1", "#d59bff"], ["#ff9fc0", "#ffc7a8"]] },
  { id: "forest", name: "Лес", desc: "Спокойный зелёный", bg: "#181d19", surface: "#202721", text: ["#edf5ee", "#a8b9aa", "#6c7d6e"], accent: ["#8fd6a0", "#6cc9a8", "#c9e48a"], onAccent: "#0b1a10", ambient: ["#6cc9a8", "#c9e48a", "#8fd6a0"], effect: "stars", waves: [["#8fd6a0", "#c9e48a"], ["#6cc9a8", "#8fd6a0"], ["#b5d98a", "#6cc9a8"]] },
  { id: "oled", name: "OLED", desc: "Чистый чёрный", bg: "#000000", surface: "#0d0d0f", text: ["#ffffff", "#a5a5a5", "#666666"], accent: ["#ffffff", "#c4c4ff", "#9a96ff"], onAccent: "#000000", ambient: ["#5a56c8", "#8f5ac8", "#5aa0c8"], effect: "stars", waves: [["#ffffff", "#9a96ff"], ["#9a96ff", "#ffffff"], ["#c497ff", "#7fd4ff"]] },
  { id: "aurora", name: "Северное сияние", desc: "Живое сияние в небе", bg: "#0e1416", surface: "#15201f", text: ["#ecfbf6", "#9fbdb6", "#62807a"], accent: ["#5effc0", "#4fc3ff", "#b18cff"], onAccent: "#04140e", ambient: ["#2fe0a0", "#4f8cff", "#a46cff"], effect: "aurora", waves: [["#5effc0", "#4fc3ff"], ["#4fc3ff", "#b18cff"], ["#b18cff", "#5effc0"]] },
  { id: "neon", name: "Неон", desc: "Киберпанк, искры", bg: "#120f1a", surface: "#1b1626", text: ["#f7f2ff", "#b3a6cc", "#706489"], accent: ["#ff3fa4", "#b14bff", "#2ee6ff"], onAccent: "#16031a", ambient: ["#ff3fa4", "#2ee6ff", "#b14bff"], effect: "sparks", waves: [["#ff3fa4", "#2ee6ff"], ["#b14bff", "#ff3fa4"], ["#2ee6ff", "#b14bff"]] },
  { id: "ocean", name: "Океан", desc: "Бирюзовая глубина", bg: "#0f1a1f", surface: "#16242a", text: ["#eaf7fb", "#9ab9c4", "#5f7f8a"], accent: ["#3fd2ff", "#2fe0c8", "#7fa8ff"], onAccent: "#031319", ambient: ["#1f9fd6", "#2fe0c8", "#3f6fff"], effect: "waves", waves: [["#3fd2ff", "#2fe0c8"], ["#2fe0c8", "#7fa8ff"], ["#7fa8ff", "#3fd2ff"]] },
  { id: "sunset", name: "Закат", desc: "Оранжево-лиловый вечер", bg: "#1d1519", surface: "#271c21", text: ["#fff1ec", "#cfb0a8", "#8c6f6a"], accent: ["#ffb35c", "#ff6f7d", "#b06cff"], onAccent: "#240b06", ambient: ["#ff8a4c", "#ff4f7a", "#9a5cff"], effect: "sparks", waves: [["#ffb35c", "#ff6f7d"], ["#ff6f7d", "#b06cff"], ["#b06cff", "#ffb35c"]] },
  { id: "lavender", name: "Лаванда", desc: "Пастельный сиреневый", bg: "#1b1922", surface: "#24212d", text: ["#f4f0ff", "#b6add0", "#77708e"], accent: ["#c4b1ff", "#a3b8ff", "#ffc4e6"], onAccent: "#150f26", ambient: ["#a68cff", "#8fa8ff", "#ff9fd8"], effect: "petals", waves: [["#c4b1ff", "#ffc4e6"], ["#a3b8ff", "#c4b1ff"], ["#ffc4e6", "#a3b8ff"]] },
  { id: "crimson", name: "Багровая", desc: "Тёмно-красная драма", bg: "#1a1214", surface: "#24181b", text: ["#fbeff0", "#c7a5a9", "#86666a"], accent: ["#ff4f5e", "#ff8a5c", "#ffd0a0"], onAccent: "#1f0306", ambient: ["#e0303f", "#ff7a4c", "#8f2030"], effect: "sparks", waves: [["#ff4f5e", "#ff8a5c"], ["#ff8a5c", "#ffd0a0"], ["#c02a3a", "#ff4f5e"]] },
  { id: "coffee", name: "Кофе", desc: "Уютный коричневый", bg: "#1c1714", surface: "#26201b", text: ["#f6ede4", "#bfab98", "#80705f"], accent: ["#d8a46a", "#c07a50", "#f0d3a8"], onAccent: "#1d1006", ambient: ["#b07840", "#8a5530", "#d8a46a"], effect: "none", waves: [["#d8a46a", "#f0d3a8"], ["#c07a50", "#d8a46a"], ["#f0d3a8", "#c07a50"]] },
  { id: "mono", name: "Монохром", desc: "Без цвета, только свет", bg: "#161616", surface: "#202020", text: ["#f2f2f2", "#a0a0a0", "#666666"], accent: ["#ffffff", "#d0d0d0", "#a0a0a0"], onAccent: "#000000", ambient: ["#808080", "#5a5a5a", "#a0a0a0"], effect: "none", waves: [["#ffffff", "#9a9a9a"], ["#cfcfcf", "#ffffff"], ["#9a9a9a", "#cfcfcf"]] },
  { id: "matcha", name: "Матча", desc: "Мягкий зелёный чай", bg: "#191c16", surface: "#22261e", text: ["#f2f6ea", "#b0b99f", "#717a62"], accent: ["#b8d98a", "#e3e8a0", "#8fc9a0"], onAccent: "#121a06", ambient: ["#8fbf5a", "#d0d878", "#6ab08a"], effect: "petals", waves: [["#b8d98a", "#e3e8a0"], ["#8fc9a0", "#b8d98a"], ["#e3e8a0", "#8fc9a0"]] },
  { id: "cosmos", name: "Космос", desc: "Фиолетовая бездна, звёзды", bg: "#0f0d1a", surface: "#171428", text: ["#f1eeff", "#aaa3cc", "#6b6589"], accent: ["#a78bff", "#ff7ad9", "#6fd8ff"], onAccent: "#120a26", ambient: ["#6a4cff", "#ff4fc8", "#3fb8ff"], effect: "stars", waves: [["#a78bff", "#ff7ad9"], ["#6fd8ff", "#a78bff"], ["#ff7ad9", "#6fd8ff"]] },
  { id: "amber", name: "Янтарь", desc: "Золотистый тёплый свет", bg: "#1c1810", surface: "#262016", text: ["#fbf3e2", "#c9b690", "#857455"], accent: ["#ffc94a", "#ff9f3a", "#ffe08a"], onAccent: "#221704", ambient: ["#ffb02e", "#ff7a1f", "#ffd76a"], effect: "sparks", waves: [["#ffc94a", "#ff9f3a"], ["#ffe08a", "#ffc94a"], ["#ff9f3a", "#ffe08a"]] },
  { id: "mint", name: "Мята", desc: "Свежая, с лёгким снегом", bg: "#121a19", surface: "#192423", text: ["#ecfbf7", "#9fc2ba", "#62857d"], accent: ["#7ff5d2", "#9ee6ff", "#d0ffb0"], onAccent: "#04170f", ambient: ["#3fe0b0", "#5fc8ff", "#a6f07a"], effect: "snow", waves: [["#7ff5d2", "#9ee6ff"], ["#d0ffb0", "#7ff5d2"], ["#9ee6ff", "#d0ffb0"]] },
  { id: "rosegold", name: "Розовое золото", desc: "Пудровый и золото", bg: "#1e191a", surface: "#282123", text: ["#fbf0ee", "#c9aeaa", "#89706c"], accent: ["#f5b8a8", "#e8c39a", "#ff9fb4"], onAccent: "#26120d", ambient: ["#e89a88", "#d8a86a", "#ff8aa8"], effect: "petals", waves: [["#f5b8a8", "#e8c39a"], ["#ff9fb4", "#f5b8a8"], ["#e8c39a", "#ff9fb4"]] },
  { id: "dusk", name: "Сумерки", desc: "Индиго и персик, сияние", bg: "#13131f", surface: "#1b1b2c", text: ["#f0f0ff", "#a8a8c8", "#6a6a8a"], accent: ["#ffb199", "#8f9bff", "#ff8fc8"], onAccent: "#1a0e0a", ambient: ["#5a5fff", "#ff8a6a", "#c86aff"], effect: "aurora", waves: [["#ffb199", "#8f9bff"], ["#8f9bff", "#ff8fc8"], ["#ff8fc8", "#ffb199"]] },
  { id: "nightcity", name: "Ночной город", desc: "Неоновые вывески во тьме", bg: "#0d1020", surface: "#141a30", text: ["#eef1ff", "#9ca6d0", "#5f688f"], accent: ["#ff5fa2", "#7a5cff", "#36d6ff"], onAccent: "#1a0410", ambient: ["#ff3f8f", "#5a3cff", "#1fb8ff"], effect: "sparks", waves: [["#ff5fa2", "#36d6ff"], ["#7a5cff", "#ff5fa2"], ["#36d6ff", "#7a5cff"]] },
  { id: "glacier", name: "Ледник", desc: "Холодный голубой, снег", bg: "#121820", surface: "#1a222d", text: ["#f0f7ff", "#a6b6c9", "#68788c"], accent: ["#a8dcff", "#d6ecff", "#8ab4ff"], onAccent: "#07121e", ambient: ["#5fb0ff", "#a0d8ff", "#6f8cff"], effect: "snow", waves: [["#a8dcff", "#d6ecff"], ["#8ab4ff", "#a8dcff"], ["#d6ecff", "#8ab4ff"]] },
  { id: "emerald", name: "Изумруд", desc: "Насыщенный драгоценный", bg: "#0e1814", surface: "#14221c", text: ["#eafbf2", "#98bfaa", "#5c816c"], accent: ["#3fe08f", "#2fc4b0", "#b8f060"], onAccent: "#03160b", ambient: ["#1fbf6f", "#1fa8a0", "#8fd040"], effect: "stars", waves: [["#3fe08f", "#2fc4b0"], ["#b8f060", "#3fe08f"], ["#2fc4b0", "#b8f060"]] },
  { id: "peach", name: "Персик", desc: "Мягкий и уютный", bg: "#1f1917", surface: "#2a211e", text: ["#fff3ee", "#d0b2a6", "#8f7266"], accent: ["#ffb48f", "#ffcfa0", "#ff9a9a"], onAccent: "#2a1206", ambient: ["#ff9466", "#ffbf80", "#ff7a7a"], effect: "petals", waves: [["#ffb48f", "#ffcfa0"], ["#ff9a9a", "#ffb48f"], ["#ffcfa0", "#ff9a9a"]] },
  { id: "vampire", name: "Вампир", desc: "Тёмный пурпур и кровь", bg: "#160f16", surface: "#21161f", text: ["#f8eef5", "#bfa3b6", "#7f6476"], accent: ["#e0386a", "#9a4cff", "#ff7a9a"], onAccent: "#1c0309", ambient: ["#b0204a", "#6a2cc8", "#e04a6a"], effect: "stars", waves: [["#e0386a", "#9a4cff"], ["#ff7a9a", "#e0386a"], ["#9a4cff", "#ff7a9a"]] },
  { id: "kyoto", name: "Киото", desc: "Кленовый багрянец и золото", bg: "#1a1314", surface: "#251b1c", text: ["#faf0ed", "#c8aca8", "#886f6c"], accent: ["#e85d4a", "#f2b857", "#ff8a75"], onAccent: "#1e0704", ambient: ["#d94838", "#f0a840", "#c93b50"], effect: "petals", waves: [["#e85d4a", "#f2b857"], ["#ff8a75", "#e85d4a"], ["#f2b857", "#ff8a75"]] },
  { id: "tokyo_rain", name: "Токио Дождь", desc: "Мокрый асфальт и неон", bg: "#11151d", surface: "#181e29", text: ["#eaf2fc", "#9db0c7", "#617288"], accent: ["#4dc9ff", "#ff68a8", "#7d8cff"], onAccent: "#05141f", ambient: ["#2d9fe0", "#e64f90", "#5568f0"], effect: "snow", waves: [["#4dc9ff", "#ff68a8"], ["#7d8cff", "#4dc9ff"], ["#ff68a8", "#7d8cff"]] },
  { id: "ghibli", name: "Студия ветра", desc: "Уютный луг и тёплое небо", bg: "#161b17", surface: "#1f2620", text: ["#f3f6ef", "#b2bda9", "#737f6b"], accent: ["#9cd88f", "#7ec4cf", "#f0d27a"], onAccent: "#0e1909", ambient: ["#6ebc64", "#55a8ba", "#d9b85c"], effect: "waves", waves: [["#9cd88f", "#7ec4cf"], ["#f0d27a", "#9cd88f"], ["#7ec4cf", "#f0d27a"]] },
  { id: "akiba", name: "Акихабара", desc: "Электрический лайм и витрины", bg: "#12101a", surface: "#1c1828", text: ["#f5f4ff", "#afa8cc", "#6e688c"], accent: ["#a6ff4d", "#ff47b8", "#3de8ff"], onAccent: "#0d1a02", ambient: ["#7ce026", "#e62e9e", "#20c4e8"], effect: "sparks", waves: [["#a6ff4d", "#ff47b8"], ["#3de8ff", "#a6ff4d"], ["#ff47b8", "#3de8ff"]] },
  { id: "shrine", name: "Тории", desc: "Киноварь святилища", bg: "#191212", surface: "#241919", text: ["#faf2ef", "#c9ada7", "#876e69"], accent: ["#ff5238", "#ffc266", "#ff8a6b"], onAccent: "#210502", ambient: ["#e03a24", "#ffa83d", "#bf2a2a"], effect: "sparks", waves: [["#ff5238", "#ffc266"], ["#ff8a6b", "#ff5238"], ["#ffc266", "#ff8a6b"]] },
  { id: "abyss", name: "Бездна", desc: "Биолюминесценция океана", bg: "#0b111a", surface: "#111a28", text: ["#e8f4ff", "#94aec9", "#58708a"], accent: ["#2bf0d0", "#4f8eff", "#9d7bff"], onAccent: "#031614", ambient: ["#1cc9af", "#346eff", "#7d5aff"], effect: "aurora", waves: [["#2bf0d0", "#4f8eff"], ["#9d7bff", "#2bf0d0"], ["#4f8eff", "#9d7bff"]] },
  { id: "synthwave", name: "Синтвейв", desc: "Ретро 80-х и закат", bg: "#170e22", surface: "#211530", text: ["#fbf0ff", "#c0a3d4", "#7e6391"], accent: ["#ff4fd8", "#ff9e3d", "#3be8ff"], onAccent: "#1f0319", ambient: ["#e02cb8", "#f07a24", "#24c8eb"], effect: "aurora", waves: [["#ff4fd8", "#ff9e3d"], ["#3be8ff", "#ff4fd8"], ["#ff9e3d", "#3be8ff"]] },
  { id: "moonlight", name: "Лунный свет", desc: "Серебро и ночной бархат", bg: "#12131a", surface: "#1a1c26", text: ["#f4f6fc", "#aab1c4", "#6b7285"], accent: ["#c7d6ff", "#9bb4ff", "#e2d4ff"], onAccent: "#0b0f1f", ambient: ["#8ca6f0", "#768ce0", "#b399e6"], effect: "stars", waves: [["#c7d6ff", "#9bb4ff"], ["#e2d4ff", "#c7d6ff"], ["#9bb4ff", "#e2d4ff"]] },
  { id: "plum", name: "Слива", desc: "Тёмный инжир и нежный розовый", bg: "#1a1219", surface: "#241923", text: ["#faf0f8", "#c4a3be", "#83667e"], accent: ["#e378d0", "#b287ff", "#ff9eb5"], onAccent: "#1e0619", ambient: ["#c44cb0", "#8e62e6", "#eb7594"], effect: "petals", waves: [["#e378d0", "#b287ff"], ["#ff9eb5", "#e378d0"], ["#b287ff", "#ff9eb5"]] },
  { id: "citrus", name: "Юдзу", desc: "Японский цитрус и мята", bg: "#181a13", surface: "#22251b", text: ["#f7f8ee", "#b9be9f", "#7a8064"], accent: ["#ffd94a", "#a3e65c", "#ff9d47"], onAccent: "#1e1702", ambient: ["#e6ba28", "#7ec83e", "#e67c2e"], effect: "waves", waves: [["#ffd94a", "#a3e65c"], ["#ff9d47", "#ffd94a"], ["#a3e65c", "#ff9d47"]] },
  { id: "obsidian", name: "Обсидиан", desc: "Вулканическое стекло и рубин", bg: "#0d0d10", surface: "#15151a", text: ["#f4f4f7", "#a3a3ad", "#65656f"], accent: ["#ff5773", "#ff9973", "#b88cff"], onAccent: "#1f0409", ambient: ["#cf2d4c", "#e0704c", "#8e5ee0"], effect: "sparks", waves: [["#ff5773", "#ff9973"], ["#b88cff", "#ff5773"], ["#ff9973", "#b88cff"]] },
  { id: "nord", name: "Норд", desc: "Скандинавская пастель", bg: "#171b22", surface: "#202630", text: ["#eceff4", "#adb7c7", "#6f7a8c"], accent: ["#88c0d0", "#81a1c1", "#a3be8c"], onAccent: "#0b141a", ambient: ["#5e9eb0", "#5b7da0", "#7c9e64"], effect: "snow", waves: [["#88c0d0", "#81a1c1"], ["#a3be8c", "#88c0d0"], ["#81a1c1", "#a3be8c"]] },
  { id: "dracula", name: "Носферату", desc: "Контрастный готический неон", bg: "#161722", surface: "#1f2130", text: ["#f8f8f2", "#b2b5cc", "#727691"], accent: ["#bd93f9", "#ff79c6", "#50fa7b"], onAccent: "#130924", ambient: ["#9463e0", "#e04da8", "#2fd65a"], effect: "stars", waves: [["#bd93f9", "#ff79c6"], ["#50fa7b", "#bd93f9"], ["#ff79c6", "#50fa7b"]] },
  { id: "solaris", name: "Солярис", desc: "Солнечная корона и кобальт", bg: "#14161e", surface: "#1c1f2b", text: ["#faf7ef", "#bab6aa", "#7c7970"], accent: ["#ffb833", "#ff6b4a", "#5ec2ff"], onAccent: "#1f1202", ambient: ["#e69619", "#e04c2d", "#339ee6"], effect: "aurora", waves: [["#ffb833", "#ff6b4a"], ["#5ec2ff", "#ffb833"], ["#ff6b4a", "#5ec2ff"]] },
];

/**
 * Finds a theme (falls back to the first one).
 * @param id Theme id.
 */
export function themeById(id: string): ThemeDef {
  const custom = parseCustomTheme(id);
  if (custom) return buildCustomTheme(custom.accent, custom.bg, custom.effect);
  return THEME_DEFS.find((t) => t.id === id) ?? (THEME_DEFS[0] as ThemeDef);
}

/** Prefix of user-defined theme ids: `custom:<accent>:<background>:<effect>`. */
export const CUSTOM_PREFIX = "custom:";

/** All effect kinds. */
const EFFECTS = ["waves", "petals", "snow", "sparks", "stars", "aurora", "none"] as const;

/**
 * Parses `#rgb` / `#rrggbb`.
 * @param hex Colour.
 * @returns `[r, g, b]` 0..255 or `null`.
 */
function parseHex(hex: string): [number, number, number] | null {
  let h = hex.trim().replace(/^#/, "");
  if (/^[0-9a-f]{3}$/i.test(h)) h = h.replace(/./g, (c) => c + c);
  if (!/^[0-9a-f]{6}$/i.test(h)) return null;
  return [0, 2, 4].map((i) => Number.parseInt(h.slice(i, i + 2), 16)) as [number, number, number];
}

/**
 * Mixes two colours.
 * @param a First colour.
 * @param b Second colour.
 * @param t Share of `b` (0..1).
 * @returns `#rrggbb`.
 */
export function mixHex(a: string, b: string, t: number): string {
  const x = parseHex(a) ?? [0, 0, 0];
  const y = parseHex(b) ?? [0, 0, 0];
  return `#${x.map((v, i) => Math.round(v + ((y[i] ?? 0) - v) * t).toString(16).padStart(2, "0")).join("")}`;
}

/**
 * Rotates the hue of a colour.
 * @param hex Colour.
 * @param deg Degrees.
 * @returns `#rrggbb`.
 */
export function rotateHue(hex: string, deg: number): string {
  const [r, g, b] = (parseHex(hex) ?? [255, 255, 255]).map((v) => v / 255) as [number, number, number];
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  const d = max - min;
  const sat = d === 0 ? 0 : d / (1 - Math.abs(2 * l - 1));
  let h = 0;
  if (d !== 0) {
    if (max === r) h = ((g - b) / d) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
  }
  h = (((h * 60 + deg) % 360) + 360) % 360;
  const c = (1 - Math.abs(2 * l - 1)) * sat;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = l - c / 2;
  const [r1, g1, b1] = h < 60 ? [c, x, 0] : h < 120 ? [x, c, 0] : h < 180 ? [0, c, x] : h < 240 ? [0, x, c] : h < 300 ? [x, 0, c] : [c, 0, x];
  return `#${[r1, g1, b1].map((v) => Math.round((v + m) * 255).toString(16).padStart(2, "0")).join("")}`;
}

/**
 * Relative luminance (0..1) of a colour.
 * @param hex Colour.
 */
export function luminance(hex: string): number {
  const [r, g, b] = (parseHex(hex) ?? [0, 0, 0]).map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/**
 * Builds a custom theme id.
 * @param accent Accent colour.
 * @param bg Background colour.
 * @param effect Background effect.
 */
export function customThemeId(accent: string, bg: string, effect: ThemeEffect = "waves"): string {
  return `${CUSTOM_PREFIX}${accent}:${bg}:${effect}`;
}

/**
 * Parses a custom theme id.
 * @param id Theme id.
 * @returns Parts or `null` when `id` is not a valid custom theme.
 */
export function parseCustomTheme(id: string): { accent: string; bg: string; effect: ThemeEffect } | null {
  if (!id.startsWith(CUSTOM_PREFIX)) return null;
  const [accent = "", bg = "", fx = "waves"] = id.slice(CUSTOM_PREFIX.length).split(":");
  if (!parseHex(accent) || !parseHex(bg)) return null;
  return { accent, bg, effect: EFFECTS.find((e) => e === fx) ?? "waves" };
}

/**
 * Generates a full palette from an accent and a background colour. Too-bright backgrounds are
 * darkened (the interface is designed for dark surfaces).
 * @param accent Accent colour.
 * @param bgIn Background colour.
 * @param effect Background effect.
 */
export function buildCustomTheme(accent: string, bgIn: string, effect: ThemeEffect = "waves"): ThemeDef {
  let bg = mixHex(bgIn, bgIn, 0);
  for (let i = 0; i < 12 && luminance(bg) > 0.03; i++) bg = mixHex(bg, "#000000", 0.25);
  const a2 = rotateHue(accent, 35);
  const a3 = rotateHue(accent, -40);
  const text0 = mixHex("#f6f6f8", accent, 0.06);
  return {
    id: customThemeId(accent, bgIn, effect),
    name: "Своя тема",
    desc: "Ваши цвета",
    bg,
    surface: mixHex(bg, text0, 0.05),
    text: [text0, mixHex(text0, bg, 0.35), mixHex(text0, bg, 0.6)],
    accent: [accent, a2, a3],
    onAccent: luminance(accent) > 0.3 ? mixHex(bg, "#000000", 0.5) : "#ffffff",
    ambient: [accent, a2, a3],
    effect,
    waves: [[accent, a2], [a3, accent], [a2, a3]],
  };
}

/**
 * Random preset theme different from the current one.
 * @param current Current theme id.
 * @param rnd Random source (tests).
 */
export function randomThemeId(current: string, rnd: () => number = Math.random): string {
  const pool = THEME_DEFS.filter((t) => t.id !== current);
  return (pool[Math.floor(rnd() * pool.length)] ?? (THEME_DEFS[0] as ThemeDef)).id;
}

/**
 * Hex → `r, g, b` triple string.
 * @param hex `#rrggbb`.
 */
export function rgbOf(hex: string): string {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex.trim());
  if (!m) return "255, 255, 255";
  return [m[1], m[2], m[3]].map((h) => Number.parseInt(h ?? "0", 16)).join(", ");
}

/**
 * CSS custom properties of a theme.
 * @param t Theme.
 * @param surfaceOpacity Panel opacity 0.5..1 (1 = solid).
 * @returns Property → value map.
 */
export function themeVars(t: ThemeDef, surfaceOpacity: number): Record<string, string> {
  const o = Math.min(1, Math.max(0.5, surfaceOpacity));
  const [a1, a2, a3] = t.accent;
  const [m1, m2, m3] = t.ambient;
  return {
    "--bg-0": t.bg,
    "--bg-1": t.surface,
    "--bg-2": `color-mix(in srgb, ${t.surface} 82%, ${t.text[0]} 6%)`,
    "--text": t.text[0],
    "--text-2": t.text[1],
    "--text-3": t.text[2],
    "--accent": a1,
    "--accent-2": a2,
    "--accent-3": a3,
    "--accent-soft": `rgba(${rgbOf(a1)}, 0.15)`,
    "--accent-glow": `rgba(${rgbOf(a1)}, 0.3)`,
    "--on-accent": t.onAccent,
    "--amb-1": `rgba(${rgbOf(m1)}, 0.2)`,
    "--amb-2": `rgba(${rgbOf(m2)}, 0.13)`,
    "--amb-3": `rgba(${rgbOf(m3)}, 0.1)`,
    "--grad": `linear-gradient(120deg, ${a1}, ${a2} 55%, ${a3})`,
    "--grad-text": `linear-gradient(120deg, ${t.text[0]} 10%, ${a1} 140%)`,
    "--img-filter": t.imgFilter ?? "none",
    "--surface-rgb": rgbOf(t.surface),
    "--surface-o": String(o),
    "--panel": `rgba(${rgbOf(t.surface)}, ${o})`,
    "--panel-strong": `rgba(${rgbOf(t.surface)}, ${Math.min(1, o + 0.08)})`,
    "--control": `color-mix(in srgb, ${t.surface} 88%, ${t.text[0]} 8%)`,
    "--control-hover": `color-mix(in srgb, ${t.surface} 80%, ${t.text[0]} 14%)`,
    "--line": `rgba(${rgbOf(t.text[0])}, 0.08)`,
    "--line-hi": `rgba(${rgbOf(t.text[0])}, 0.16)`,
    "--glass-line": `rgba(${rgbOf(t.text[0])}, 0.08)`,
    "--glass-line-hi": `rgba(${rgbOf(t.text[0])}, 0.16)`,
    "--glass-border": `rgba(${rgbOf(t.text[0])}, 0.08)`,
  };
}

/**
 * Effect to use for a theme given the user preference.
 * @param t Theme.
 * @param pref `auto` or an explicit effect.
 */
export function effectFor(t: ThemeDef, pref: string): ThemeEffect {
  if (pref === "auto") return t.effect;
  return (["waves", "petals", "snow", "sparks", "stars", "aurora", "none"] as const).find((e) => e === pref) ?? t.effect;
}
