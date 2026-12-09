/**
 * Animated First-Run Onboarding Wizard:
 * 5 interactive steps with live theme previews, AniLib OAuth/token login,
 * interactive 3D parallax preview, AI model one-click setup, and summary.
 * @module components/OnboardingWizard
 */
import { useQuery } from "@tanstack/react-query";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  CheckCircle2,
  Cpu,
  Download,
  FileJson,
  Gauge,
  KeyRound,
  Layers,
  Loader2,
  LogIn,
  Palette,
  Rocket,
  Sparkles,
  UserCheck,
} from "lucide-react";
import { useEffect, useState, type MouseEvent, type ReactNode } from "react";
import { onBackend } from "../lib/events";
import { formatBytes } from "../lib/format";
import { ipc, toAppError } from "../lib/ipc";
import { EFFECT_LABELS, THEMES, ThemeMock } from "./ThemePicker";
import { themeById } from "../lib/themes";
import type { ModelProgress, ParallaxRenderMode } from "../lib/types";
import { useAuth } from "../state/auth";
import { useSettings } from "../state/settings";
import { useToast } from "../state/toast";
import { Logo } from "./Logo";
import { Slider } from "./Slider";
import { Switch } from "./ui";

const STEPS = [
  { id: "welcome", label: "Старт" },
  { id: "theme", label: "Тема" },
  { id: "auth", label: "Аккаунт" },
  { id: "ai", label: "ИИ и 3D" },
  { id: "done", label: "Готово" },
] as const;

const FEATURED_THEMES = new Set([
  "dark",
  "midnight",
  "sakura",
  "kyoto",
  "tokyo_rain",
  "ghibli",
  "aurora",
  "neon",
  "synthwave",
  "abyss",
  "nord",
  "dracula",
]);

export function OnboardingWizard(): ReactNode {
  const { settings, ready, update } = useSettings();
  const { user, login, importToken } = useAuth();
  const toast = useToast();

  const [manualOpen, setManualOpen] = useState(false);
  const [closing, setClosing] = useState(false);
  const [step, setStep] = useState(0);
  const [dir, setDir] = useState<"next" | "prev">("next");
  const [showAllThemes, setShowAllThemes] = useState(false);

  // Auth step state
  const [authBusy, setAuthBusy] = useState<"login" | "import" | null>(null);
  const [showTokenBox, setShowTokenBox] = useState(false);
  const [tokenJson, setTokenJson] = useState("");

  // AI step state & live 3D card pointer coords
  const [tilt, setTilt] = useState<{ x: number; y: number; hover: boolean }>({ x: 0, y: 0, hover: false });
  const [dlProgress, setDlProgress] = useState<ModelProgress | null>(null);
  const mt = useQuery({ queryKey: ["mt-status"], queryFn: ipc.mtStatus, enabled: ready && (!settings.onboardingCompleted || manualOpen) });

  useEffect(() => {
    const onOpen = (): void => {
      setClosing(false);
      setStep(0);
      setManualOpen(true);
    };
    window.addEventListener("anilib:open-onboarding", onOpen);
    return () => window.removeEventListener("anilib:open-onboarding", onOpen);
  }, []);

  useEffect(() => {
    const u1 = onBackend("models://progress", (p) => {
      setDlProgress(p.done ? null : p);
      if (p.done) {
        void mt.refetch();
        toast.show("ИИ-модель успешно установлена", "success");
      }
    }).catch(() => () => undefined);
    const u2 = onBackend("models://error", (e) => {
      setDlProgress(null);
      toast.show(`Ошибка загрузки модели: ${e.message}`, "error");
    }).catch(() => () => undefined);
    return () => {
      void u1.then((f) => f());
      void u2.then((f) => f());
    };
  }, [mt.refetch, toast]);

  const isOpen = (ready && !settings.onboardingCompleted) || manualOpen;
  if (!isOpen) return null;

  const finishWizard = (): void => {
    setClosing(true);
    window.setTimeout(() => {
      setManualOpen(false);
      setClosing(false);
      void update({ onboardingCompleted: true });
    }, 260);
  };

  const goTo = (nextStep: number): void => {
    const clamped = Math.max(0, Math.min(STEPS.length - 1, nextStep));
    if (clamped === step) return;
    setDir(clamped > step ? "next" : "prev");
    setStep(clamped);
  };

  const doOAuth = async (): Promise<void> => {
    setAuthBusy("login");
    try {
      const u = await login();
      toast.show(`Добро пожаловать, ${u.username}!`, "success");
    } catch (e) {
      const err = toAppError(e);
      if (err.kind !== "cancelled") toast.show(err.message, "error");
    } finally {
      setAuthBusy(null);
    }
  };

  const doImport = async (raw: string = tokenJson): Promise<void> => {
    setAuthBusy("import");
    try {
      const u = await importToken(raw);
      toast.show(`Вход выполнен: ${u.username}`, "success");
      setTokenJson("");
      setShowTokenBox(false);
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    } finally {
      setAuthBusy(null);
    }
  };

  const startModel = async (kind: "depth-mini" | "moge" | "upscale"): Promise<void> => {
    try {
      setDlProgress({ id: kind, file: "model.safetensors", received: 0, total: 0, overall: 0, done: false });
      if (kind === "depth-mini") await ipc.depthMiniDownload();
      else if (kind === "moge") await ipc.mogeDownload();
      else await ipc.upscaleDownload();
    } catch (e) {
      setDlProgress(null);
      toast.show(toAppError(e).message, "error");
    }
  };

  const curTheme = themeById(settings.theme);
  const depthReady = !!mt.data?.depthReady;
  const mogeReady = !!mt.data?.mogeReady;
  const upscaleReady = !!mt.data?.upscaleReady;
  const visibleThemes = showAllThemes ? THEMES : THEMES.filter((t) => FEATURED_THEMES.has(t.id));

  const onPreviewMove = (e: MouseEvent<HTMLDivElement>): void => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / Math.max(1, rect.width) - 0.5) * 2;
    const y = ((e.clientY - rect.top) / Math.max(1, rect.height) - 0.5) * 2;
    setTilt({ x, y, hover: true });
  };

  return (
    <div className={`onb-backdrop${closing ? " is-closing" : ""}`} role="dialog" aria-modal="true" aria-label="Мастер настройки AniLib">
      <div className="onb-card">
        <div className="onb-head">
          <div className="onb-steps" role="tablist" aria-label="Шаги настройки">
            {STEPS.map((st, idx) => (
              <button
                key={st.id}
                type="button"
                role="tab"
                aria-selected={step === idx}
                className={`onb-step-pill${step === idx ? " is-active" : ""}${idx < step ? " is-done" : ""}`}
                onClick={() => goTo(idx)}
              >
                <span className="onb-step-num">{idx < step ? <Check size={12} /> : idx + 1}</span>
                <span>{st.label}</span>
              </button>
            ))}
          </div>
          <button type="button" className="btn ghost sm" onClick={finishWizard}>
            Пропустить
          </button>
        </div>

        <div className="onb-progress-track">
          <div className="onb-progress-fill" style={{ width: `${((step + 1) / STEPS.length) * 100}%` }} />
        </div>

        <div className="onb-body">
          <div key={step} className={`onb-stage ${dir === "next" ? "wiz-next" : "wiz-prev"}`}>
            {step === 0 && (
              <div className="onb-hero">
                <div className="onb-logo-halo">
                  <Logo size={80} animated />
                </div>
                <h1 className="h1" style={{ margin: 0 }}>
                  Добро пожаловать в AniLib
                </h1>
                <p className="muted" style={{ maxWidth: 560, margin: 0, lineHeight: 1.55 }}>
                  За минуту настроим внешний вид, аккаунт и локальные ИИ-улучшения на вашем ПК — всё с живыми превью прямо здесь.
                </p>
                <div className="onb-features">
                  <div className="onb-feat">
                    <span className="onb-feat-icon">
                      <Palette size={17} />
                    </span>
                    <div className="setting-title">40 живых тем</div>
                    <div className="setting-desc">От спокойного Киото до OLED и Синтвейва с волнами, лепестками или сиянием.</div>
                  </div>
                  <div className="onb-feat">
                    <span className="onb-feat-icon">
                      <Layers size={17} />
                    </span>
                    <div className="setting-title">Объёмный 3D-параллакс</div>
                    <div className="setting-desc">Многослойная глубина обложек, превью серий и поставленного на паузу кадра.</div>
                  </div>
                  <div className="onb-feat">
                    <span className="onb-feat-icon">
                      <Sparkles size={17} />
                    </span>
                    <div className="setting-title">Сакуга v3 и D3-Omni</div>
                    <div className="setting-desc">Плавная интерполяция анимации без гостинга, Anime4K-чёткость и Ambilight.</div>
                  </div>
                </div>
              </div>
            )}

            {step === 1 && (
              <div className="stack" style={{ gap: 16 }}>
                <div>
                  <h2 className="h2" style={{ margin: 0 }}>
                    Выберите атмосферу интерфейса
                  </h2>
                  <div className="setting-desc" style={{ marginTop: 4 }}>
                    Нажмите на любую карточку — весь клиент перекрасится мгновенно, вживую.
                  </div>
                </div>
                <div className="onb-split">
                  <div className="stack" style={{ gap: 12 }}>
                    <div className="onb-model-box">
                      <div className="setting-title">Живое превью: {curTheme.name}</div>
                      <ThemeMock t={{ id: curTheme.id, name: curTheme.name, desc: curTheme.desc, bg: curTheme.bg, glow: [curTheme.ambient[0], curTheme.ambient[1]], grad: `linear-gradient(90deg, ${curTheme.accent.join(", ")})` }} height={130} />
                      <div className="setting-desc">{curTheme.desc}</div>
                    </div>
                    <div className="onb-model-box">
                      <div className="setting-title">Фоновый эффект</div>
                      <select
                        className="select"
                        aria-label="Фоновый эффект в мастере"
                        value={settings.effect}
                        onChange={(e) => void update({ effect: e.target.value })}
                      >
                        <option value="auto">Авто (по теме)</option>
                        {EFFECT_LABELS.map(([v, l]) => (
                          <option key={v} value={v}>
                            {l}
                          </option>
                        ))}
                      </select>
                      <div className="setting-title" style={{ marginTop: 4 }}>
                        Плотность стекла: {Math.round(settings.surfaceOpacity * 100)}%
                      </div>
                      <Slider
                        bare
                        label="Плотность панелей в мастере"
                        min={0.5}
                        max={1}
                        step={0.02}
                        value={settings.surfaceOpacity}
                        onChange={(v) => void update({ surfaceOpacity: v })}
                      />
                    </div>
                  </div>

                  <div className="stack" style={{ gap: 10 }}>
                    <div className="onb-theme-grid" role="radiogroup" aria-label="Темы в мастере">
                      {visibleThemes.map((t) => (
                        <button
                          key={t.id}
                          type="button"
                          role="radio"
                          aria-checked={settings.theme === t.id}
                          className="theme-tile"
                          onClick={() => void update({ theme: t.id })}
                        >
                          <ThemeMock t={t} height={66} />
                          <span>{t.name}</span>
                        </button>
                      ))}
                    </div>
                    <div className="row" style={{ justifyContent: "space-between" }}>
                      <span className="dim" style={{ fontSize: 12 }}>
                        Показано {visibleThemes.length} из {THEMES.length} тем
                      </span>
                      <button type="button" className="btn ghost sm" onClick={() => setShowAllThemes((v) => !v)}>
                        {showAllThemes ? "Свернуть список" : `Показать все ${THEMES.length} тем`}
                      </button>
                    </div>
                  </div>
                </div>
              </div>
            )}

            {step === 2 && (
              <div className="stack" style={{ gap: 16 }}>
                <div>
                  <h2 className="h2" style={{ margin: 0 }}>
                    Авторизация в AniLib
                  </h2>
                  <div className="setting-desc" style={{ marginTop: 4 }}>
                    Аккаунт синхронизирует закладки и открывает прямые видеопотоки, загрузки и перевод надписей (OCR). Можно пропустить и войти позже.
                  </div>
                </div>

                {user ? (
                  <div className="onb-model-box" style={{ padding: 20 }}>
                    <div className="row" style={{ gap: 14 }}>
                      <span className="onb-feat-icon" style={{ width: 44, height: 44, borderRadius: 12 }}>
                        <UserCheck size={22} />
                      </span>
                      <div style={{ flex: 1 }}>
                        <div className="setting-title" style={{ fontSize: 16 }}>
                          Вход выполнен: {user.username}
                        </div>
                        <div className="setting-desc">ID {user.id} · Списки и плееры AniLib уже доступны.</div>
                      </div>
                      <span className="chip on">
                        <CheckCircle2 size={14} /> Подключён
                      </span>
                    </div>
                  </div>
                ) : (
                  <div className="stack" style={{ gap: 12 }}>
                    <div className="onb-model-box" style={{ padding: 18 }}>
                      <div className="setting-title">Шаг 1 · Официальный вход (рекомендуется)</div>
                      <div className="setting-desc">
                        Откроется безопасное окно входа AniLib. Приложение не видит пароль и сохраняет токен локально.
                      </div>
                      <div className="row" style={{ marginTop: 4 }}>
                        <button type="button" className="btn primary" disabled={authBusy !== null} onClick={() => void doOAuth()}>
                          {authBusy === "login" ? <Loader2 size={16} className="spin" /> : <LogIn size={16} />}
                          {authBusy === "login" ? "Ожидаю вход в окне…" : "Войти через аккаунт AniLib"}
                        </button>
                        <label className="btn sm" style={{ cursor: "pointer" }}>
                          <FileJson size={14} /> Импорт auth.json
                          <input
                            type="file"
                            accept=".json,application/json"
                            hidden
                            aria-label="Файл auth.json в мастере"
                            onChange={(e) => {
                              const f = e.target.files?.[0];
                              e.target.value = "";
                              if (f) void f.text().then((txt) => doImport(txt));
                            }}
                          />
                        </label>
                        <button type="button" className="btn ghost sm" onClick={() => setShowTokenBox((v) => !v)}>
                          <KeyRound size={14} /> Вставить токен
                        </button>
                      </div>
                      {showTokenBox && (
                        <div className="stack" style={{ gap: 8, marginTop: 8 }}>
                          <div className="setting-desc">
                            В консоли браузера на сайте выполните <span className="code">copy(localStorage.getItem("auth"))</span> и вставьте JSON:
                          </div>
                          <textarea
                            className="input"
                            rows={4}
                            value={tokenJson}
                            onChange={(e) => setTokenJson(e.target.value)}
                            placeholder='{"token":{"access_token":"…"}}'
                            aria-label="JSON токена в мастере"
                          />
                          <div>
                            <button type="button" className="btn sm primary" disabled={!tokenJson.trim() || authBusy !== null} onClick={() => void doImport(tokenJson)}>
                              {authBusy === "import" ? <Loader2 size={14} className="spin" /> : null} Импортировать токен
                            </button>
                          </div>
                        </div>
                      )}
                    </div>
                  </div>
                )}
              </div>
            )}

            {step === 3 && (
              <div className="stack" style={{ gap: 16 }}>
                <div>
                  <h2 className="h2" style={{ margin: 0 }}>
                    ИИ-функции, 3D-параллакс и Сакуга v3
                  </h2>
                  <div className="setting-desc" style={{ marginTop: 4 }}>
                    Пошевелите мышкой по карточке слева — так будут вести себя обложки и кадры на паузе.
                  </div>
                </div>
                <div className="onb-split">
                  <div className="onb-3d-stage">
                    <div
                      className={`onb-3d-card${!tilt.hover && (settings.parallax.autoMotion ?? true) ? " is-auto" : ""}`}
                      style={
                        {
                          "--px": tilt.hover ? tilt.x * (settings.parallax.enabled ? settings.parallax.intensity : 0) : 0,
                          "--py": tilt.hover ? tilt.y * (settings.parallax.enabled ? settings.parallax.intensity : 0) : 0,
                        } as React.CSSProperties
                      }
                      onMouseMove={onPreviewMove}
                      onMouseLeave={() => setTilt({ x: 0, y: 0, hover: false })}
                    >
                      <div className="onb-3d-layer-bg" />
                      <div className="onb-3d-layer-mid">
                        <svg width="160" height="160" viewBox="0 0 160 160" aria-hidden>
                          <circle cx="80" cy="80" r="62" fill="none" stroke="rgba(255,255,255,0.22)" strokeWidth="1.5" strokeDasharray="6 6" />
                          <polygon points="80,24 128,118 32,118" fill="rgba(255,255,255,0.08)" stroke="rgba(255,255,255,0.28)" strokeWidth="1.5" />
                        </svg>
                      </div>
                      <div className="onb-3d-layer-fg">
                        <Logo size={78} animated={settings.parallax.autoMotion ?? true} />
                      </div>
                      <div className="onb-3d-layer-ui">
                        <span className="chip on" style={{ alignSelf: "flex-start", fontSize: 11 }}>
                          {settings.parallax.renderMode === "moge3d" ? "MoGe-2 3D" : settings.parallax.renderMode}
                        </span>
                        <div style={{ fontWeight: 700, fontSize: 14, color: "#fff", marginTop: 6 }}>Живое 3D-превью</div>
                        <div style={{ fontSize: 11.5, color: "rgba(255,255,255,0.75)" }}>
                          {(settings.parallax.autoMotion ?? true) ? "Плавное 3D-дыхание активно" : "Только от курсора"}
                        </div>
                      </div>
                    </div>
                    <div className="setting-desc" style={{ textAlign: "center" }}>
                      {mt.data?.computeBackend ? `Вычисления: ${mt.data.computeBackend}` : "Приоритет GPU -> многопоточный CPU"}
                    </div>
                  </div>

                  <div className="stack" style={{ gap: 10 }}>
                    <div className="onb-model-box">
                      <div className="row" style={{ justifyContent: "space-between" }}>
                        <div>
                          <div className="setting-title">3D-параллакс обложек и кадра на паузе</div>
                          <div className="setting-desc">Многослойная глубина без размытия и сглаженные края.</div>
                        </div>
                        <Switch
                          label="3D в мастере"
                          checked={settings.parallax.enabled}
                          onChange={(v) => void update({ parallax: { ...settings.parallax, enabled: v } })}
                        />
                      </div>
                      <div className="row" style={{ justifyContent: "space-between" }}>
                        <div>
                          <div className="setting-title">Авто-движение 3D без мыши</div>
                          <div className="setting-desc">Лёгкая плавная орбита, когда курсор неподвижен.</div>
                        </div>
                        <Switch
                          label="Авто-орбита в мастере"
                          checked={settings.parallax.autoMotion ?? true}
                          onChange={(v) => void update({ parallax: { ...settings.parallax, autoMotion: v } })}
                        />
                      </div>
                      <div className="row" style={{ justifyContent: "space-between" }}>
                        <div>
                          <div className="setting-title">Приоритет GPU для нейросетей</div>
                          <div className="setting-desc">Быстрее строит 3D-карты; при отсутствии — многопоточный CPU.</div>
                        </div>
                        <Switch
                          label="GPU в мастере"
                          checked={settings.parallax.preferGpu}
                          onChange={(v) => void update({ parallax: { ...settings.parallax, preferGpu: v } })}
                        />
                      </div>
                      <div className="row" style={{ justifyContent: "space-between" }}>
                        <div>
                          <div className="setting-title">Сакуга-движок v3 + D3-Omni</div>
                          <div className="setting-desc">Интерполяция кадров без гостинга + Ambilight и Flash Guard.</div>
                        </div>
                        <Switch
                          label="Сакуга в мастере"
                          checked={settings.sakuga.enabled}
                          onChange={(v) => void update({ sakuga: { ...settings.sakuga, enabled: v } })}
                        />
                      </div>
                      <div className="row" style={{ gap: 6, flexWrap: "wrap", paddingTop: 4 }}>
                        {(
                          [
                            ["moge3d", "MoGe-2 3D"],
                            ["gsplat3d", "Flash3D"],
                            ["figure3d", "3D-фигурка"],
                            ["combo3d", "Комбо 3D"],
                          ] as ReadonlyArray<[ParallaxRenderMode, string]>
                        ).map(([mode, label]) => (
                          <button
                            key={mode}
                            type="button"
                            className={`chip ${settings.parallax.renderMode === mode ? "on" : ""}`}
                            onClick={() => void update({ parallax: { ...settings.parallax, renderMode: mode } })}
                          >
                            {label}
                          </button>
                        ))}
                      </div>
                    </div>

                    <div className="onb-model-box">
                      <div className="row" style={{ justifyContent: "space-between" }}>
                        <div className="setting-title">Скачать локальные ИИ-модели (опционально)</div>
                        <Cpu size={15} className="dim" />
                      </div>
                      <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
                        {depthReady ? (
                          <span className="chip on">
                            <CheckCircle2 size={13} /> 3D-глубина
                          </span>
                        ) : (
                          <button type="button" className="btn sm primary" disabled={dlProgress !== null || mt.data?.downloading} onClick={() => void startModel("depth-mini")}>
                            {dlProgress?.id === "depth-mini" ? <Loader2 size={13} className="spin" /> : <Download size={13} />} Depth Mini (~50 МБ)
                          </button>
                        )}
                        {mogeReady ? (
                          <span className="chip on">
                            <CheckCircle2 size={13} /> MoGe-2 FP16
                          </span>
                        ) : (
                          <button type="button" className="btn sm" disabled={dlProgress !== null || mt.data?.downloading} onClick={() => void startModel("moge")}>
                            {dlProgress?.id === "moge" ? <Loader2 size={13} className="spin" /> : <Download size={13} />} MoGe-2 (~200 МБ)
                          </button>
                        )}
                        {upscaleReady ? (
                          <span className="chip on">
                            <CheckCircle2 size={13} /> Аниме-апскейл
                          </span>
                        ) : (
                          <button type="button" className="btn sm" disabled={dlProgress !== null || mt.data?.downloading} onClick={() => void startModel("upscale")}>
                            {dlProgress?.id === "upscale" ? <Loader2 size={13} className="spin" /> : <Download size={13} />} Апскейл (~2.5 МБ)
                          </button>
                        )}
                      </div>
                      {dlProgress && (
                        <div className="stack" style={{ gap: 4 }}>
                          <div className="progress">
                            <i style={{ width: `${Math.round(dlProgress.overall * 100)}%` }} />
                          </div>
                          <div className="dim" style={{ fontSize: 11.5 }}>
                            Загрузка {dlProgress.id}: {dlProgress.received > 0 ? `${formatBytes(dlProgress.received)} (${Math.round(dlProgress.overall * 100)}%)` : "подготовка…"}
                          </div>
                        </div>
                      )}
                    </div>
                  </div>
                </div>
              </div>
            )}

            {step === 4 && (
              <div className="onb-hero">
                <span className="onb-feat-icon" style={{ width: 58, height: 58, borderRadius: 16 }}>
                  <Rocket size={28} />
                </span>
                <h2 className="h1" style={{ margin: 0 }}>
                  Всё готово к просмотру!
                </h2>
                <p className="muted" style={{ maxWidth: 520, margin: 0 }}>
                  Параметры сохранены. Этот мастер всегда можно открыть заново в разделе Настройки → Аккаунт.
                </p>
                <div className="onb-features">
                  <div className="onb-feat">
                    <div className="setting-desc">Тема оформления</div>
                    <div className="setting-title">{curTheme.name}</div>
                    <div className="dim" style={{ fontSize: 11.5 }}>
                      Эффект: {settings.effect === "auto" ? curTheme.effect : settings.effect}
                    </div>
                  </div>
                  <div className="onb-feat">
                    <div className="setting-desc">Аккаунт AniLib</div>
                    <div className="setting-title">{user ? user.username : "Гость (можно войти позже)"}</div>
                    <div className="dim" style={{ fontSize: 11.5 }}>
                      {user ? `ID ${user.id}` : "Локальный просмотр"}
                    </div>
                  </div>
                  <div className="onb-feat">
                    <div className="setting-desc">3D и ИИ-движок</div>
                    <div className="setting-title">{settings.parallax.enabled ? "3D включён" : "3D выкл"} · {settings.sakuga.enabled ? "Сакуга v3" : "Сакуга по кнопке"}</div>
                    <div className="dim" style={{ fontSize: 11.5 }}>
                      Режим: {settings.parallax.renderMode}
                    </div>
                  </div>
                </div>
              </div>
            )}
          </div>
        </div>

        <div className="onb-foot">
          <button type="button" className="btn ghost" disabled={step === 0} onClick={() => goTo(step - 1)}>
            <ArrowLeft size={16} /> Назад
          </button>
          <div className="row" style={{ gap: 8 }}>
            {step < STEPS.length - 1 ? (
              <button type="button" className="btn primary" onClick={() => goTo(step + 1)}>
                Далее <ArrowRight size={16} />
              </button>
            ) : (
              <button type="button" className="btn primary" onClick={finishWizard}>
                <Gauge size={16} /> Начать просмотр
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
