/**
 * Settings: appearance (themes, waves), playback, storage, OCR + local translator, shortcuts,
 * account.
 * @module pages/SettingsPage
 */
import { useQuery } from "@tanstack/react-query";
import { Captions, CheckCircle2, Clapperboard, Download, HardDrive, Keyboard, Languages, LayoutGrid, Loader2, LogOut, Palette, PlayCircle, ScanText, Server, Sparkles, UserRound, XCircle } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { CustomThemeEditor, THEMES, ThemeMock } from "../components/ThemePicker";
import { randomThemeId } from "../lib/themes";
import { APP_SHORTCUTS } from "../components/GlobalHotkeys";
import { Segmented, Switch } from "../components/ui";
import { Slider } from "../components/Slider";
import { MtCard } from "../components/MtCard";
import { UpdateNoticeView } from "../components/UpdateNoticeView";
import { onBackend } from "../lib/events";
import { formatBytes } from "../lib/format";
import { ipc, toAppError } from "../lib/ipc";
import { notifyDepthModelInstalled, setAdvanced3DInstalledHints, setUpscalerInstalledHint } from "../lib/parallax";
import type { ModelProgress, ParallaxRenderMode, Settings, TranslatorStatus } from "../lib/types";
import { useAuth } from "../state/auth";
import { useSettings } from "../state/settings";
import { useToast } from "../state/toast";

/** Keyboard shortcut reference. */
const SHORTCUTS: ReadonlyArray<[string, string]> = [
  ["Пробел / K", "Пауза / воспроизведение"],
  ["J / L", "−10 / +10 секунд"],
  ["← / →", "−5 / +5 секунд"],
  ["↑ / ↓", "Громкость"],
  ["M", "Без звука"],
  ["F / двойной клик", "Полный экран"],
  ["N / P", "Следующая / предыдущая серия"],
  ["S", "Большой шаг вперёд"],
  ["T", "Распознавание и перевод надписей"],
  ["C", "Скриншот"],
  ["[ / ]", "Скорость медленнее / быстрее"],
  [", / .", "Кадр назад / вперёд"],
  ["I", "Картинка в картинке"],
  ["B", "Сохранить момент"],
  ["V", "Субтитры вкл / выкл"],
  ["X", "Редактор клипа"],
  ["Q / E", "Начало / конец клипа"],
  ["G", "Ключевой кадр клипа"],
  ["W", "Режим кинотеатра"],
  ["\\", "Выключить свет"],
  ["Ctrl + K", "Поиск"],
];

function SubtitlePreview({ style }: { style: Settings["subtitles"] }): ReactNode {
  const words = ["Это", "лучший", "день", "в", "моей", "жизни!"];
  const [i, setI] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => setI((x) => (x + 1) % (words.length + 3)), 420);
    return () => window.clearInterval(t);
  }, [words.length]);
  const vars = { "--sub-size": `${Math.max(12, 220 * style.size * 0.62)}px`, "--sub-color": style.color, "--sub-hl": style.highlight, "--sub-weight": style.weight, [style.position === "top" ? "top" : "bottom"]: `${style.margin * 100}%` } as React.CSSProperties;
  return (
    <div className="sub-preview">
      <div className={`subs subs-${style.background} subs-anim-${style.animation}`} style={{ ...vars, left: 0, width: "100%" }}>
        <div className="sub-cue" key={i < words.length ? "on" : "off"}>
          {i < words.length + 1 && (
            <div className="sub-line">
              {words.map((w, k) => (
                <span key={k} className={style.karaoke ? (k === i ? "w cur" : "w") : "w"}>
                  {w}{" "}
                </span>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function Row({ title, desc, children }: { title: string; desc?: ReactNode; children: ReactNode }): ReactNode {
  return (
    <div className="setting">
      <div>
        <div className="setting-title">{title}</div>
        {desc ? <div className="setting-desc">{desc}</div> : null}
      </div>
      <div className="row">{children}</div>
    </div>
  );
}

function Card({ icon: Icon, title, children }: { icon: typeof Palette; title: string; children: ReactNode }): ReactNode {
  return (
    <section className="glass panel">
      <div className="section-head">
        <span className="section-icon">
          <Icon size={17} />
        </span>
        <h2 className="h2">{title}</h2>
      </div>
      {children}
    </section>
  );
}

interface SettingsPageProps {
  /** Display-only input. Normal routes provide no notice until a native producer exists. */
  updateNotice?: unknown;
}

export default function SettingsPage({ updateNotice }: SettingsPageProps): ReactNode {
  const { settings: s, update } = useSettings();
  const { user, logout, setDialogOpen } = useAuth();
  const toast = useToast();
  const ocr = useQuery({ queryKey: ["ocr-status"], queryFn: ipc.ocrStatus });
  const mt = useQuery({ queryKey: ["mt-status"], queryFn: ipc.mtStatus });
  const [tr, setTr] = useState(s.translator);
  const [trStatus, setTrStatus] = useState<TranslatorStatus | null>(null);
  const [testing, setTesting] = useState(false);
  const [themeQuery, setThemeQuery] = useState("");

  const set = (patch: Partial<Settings>): void => void update(patch);
  const setSub = (patch: Partial<Settings["subtitles"]>): void => set({ subtitles: { ...s.subtitles, ...patch } });
  const setClip = (patch: Partial<Settings["clips"]>): void => set({ clips: { ...s.clips, ...patch } });
  const setParallax = (patch: Partial<Settings["parallax"]>): void => set({ parallax: { ...s.parallax, ...patch } });
  const setSakuga = (patch: Partial<Settings["sakuga"]>): void => set({ sakuga: { ...s.sakuga, ...patch } });
  const setD3Smart = (patch: Partial<Settings["d3Smart"]>): void => set({ d3Smart: { ...s.d3Smart, ...patch } });
  const clipsDir = useQuery({ queryKey: ["clips-dir", s.clips.dir], queryFn: ipc.clipsDir });

  const depthState = mt.data?.models.find((m) => m.id === "depth");
  const depthMiniState = mt.data?.models.find((m) => m.id === "depth-mini");
  const mogeState = mt.data?.models.find((m) => m.id === "moge");
  const triposrState = mt.data?.models.find((m) => m.id === "triposr");
  const mogeInstalled = !!(mt.data?.mogeReady ?? mogeState?.installed);
  const triposrInstalled = !!(mt.data?.triposrReady ?? triposrState?.installed);
  const baseDepthInstalled = !!(depthState?.installed || depthMiniState?.installed);
  const upscaleState = mt.data?.models.find((m) => m.id === "upscale");
  const upscaleInstalled = !!(mt.data?.upscaleReady ?? upscaleState?.installed);
  const decideState = mt.data?.models.find((m) => m.id === "decide");
  const decideInstalled = !!(mt.data?.decideReady ?? decideState?.installed);
  const [depthProgress, setDepthProgress] = useState<ModelProgress | null>(null);

  useEffect(() => {
    setUpscalerInstalledHint(upscaleInstalled);
  }, [upscaleInstalled]);

  useEffect(() => {
    setAdvanced3DInstalledHints(mogeInstalled, triposrInstalled);
  }, [mogeInstalled, triposrInstalled]);

  useEffect(() => {
    const a = onBackend("models://progress", (p) => {
      if (
        p.id !== "depth" &&
        p.id !== "depth-mini" &&
        p.id !== "moge" &&
        p.id !== "triposr" &&
        p.id !== "upscale" &&
        p.id !== "decide"
      )
        return;
      setDepthProgress(p.done ? null : p);
      if (p.done) {
        notifyDepthModelInstalled();
        void mt.refetch();
        const msg =
          p.id === "upscale"
            ? "Аниме-апскейлер установлен — чёткость 3D повышена"
            : p.id === "decide"
              ? "Модель решений D3-Edge установлена"
              : p.id === "moge"
                ? "Microsoft MoGe-2 установлена — метрическое 3D-облако и 3D-нормали активны"
                : p.id === "triposr"
                  ? "TripoSR установлена — 3D-реконструкция фигурок персонажей активна"
                  : "Модель 3D-сцены установлена — мини 3D-сцены активны";
        toast.show(msg, "success");
      }
    }).catch(() => () => undefined);
    const b = onBackend("models://error", (e) => {
      setDepthProgress(null);
      void mt.refetch();
      toast.show(`Ошибка загрузки модели: ${e.message}`, "error");
    }).catch(() => () => undefined);
    return () => {
      void a.then((f) => f());
      void b.then((f) => f());
    };
  }, [mt.refetch, toast]);

  const testTranslator = async (): Promise<void> => {
    setTesting(true);
    try {
      setTrStatus(await ipc.translatorStatus(tr));
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    } finally {
      setTesting(false);
    }
  };

  /** Starts downloading the Depth Anything V2 FP32 model (~99 MB). */
  const downloadDepth = async (): Promise<void> => {
    try {
      await ipc.depthDownload();
      setDepthProgress({ id: "depth", file: "model.safetensors", received: 0, total: 0, overall: 0, done: false });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  /** Starts downloading the quantized FP16 mini 3D scene model (~49.6 MB). */
  const downloadDepthMini = async (): Promise<void> => {
    try {
      await ipc.depthMiniDownload();
      setDepthProgress({ id: "depth-mini", file: "model.safetensors", received: 0, total: 0, overall: 0, done: false });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  /** Starts downloading Microsoft MoGe-2 Normal FP16 (~200 MB). */
  const downloadMoge = async (): Promise<void> => {
    try {
      await ipc.mogeDownload();
      setDepthProgress({ id: "moge", file: "model.safetensors", received: 0, total: 0, overall: 0, done: false });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  /** Starts downloading TripoSR (~1.6 GB) Triplane NeRF 3D character figure model. */
  const downloadTriposr = async (): Promise<void> => {
    try {
      await ipc.triposrDownload();
      setDepthProgress({ id: "triposr", file: "model.safetensors", received: 0, total: 0, overall: 0, done: false });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  /** Starts downloading the compact Real-ESRGAN AnimeVideo-v3 upscaler (~2.5 MB). */
  const downloadUpscale = async (): Promise<void> => {
    try {
      await ipc.upscaleDownload();
      setDepthProgress({ id: "upscale", file: "model.safetensors", received: 0, total: 0, overall: 0, done: false });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  /** Starts downloading the D3-Edge (`vllm-sr/d3-edge`) multimodal decision router. */
  const downloadDecide = async (): Promise<void> => {
    try {
      await ipc.decideDownload();
      setDepthProgress({ id: "decide", file: "readout.safetensors", received: 0, total: 0, overall: 0, done: false });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  return (
    <div className="settings">
      <h1 className="h1">Настройки</h1>
      <UpdateNoticeView notice={updateNotice} />

      <nav className="settings-nav" aria-label="Разделы настроек">
        {[
          ["look", "Оформление"],
          ["ui", "Интерфейс"],
          ["play", "Просмотр"],
          ["subs", "Субтитры"],
          ["clips", "Клипы"],
          ["parallax", "Параллакс"],
          ["store", "Хранилище"],
          ["ocr", "Распознавание"],
          ["keys", "Клавиши"],
          ["acc", "Аккаунт"],
        ].map(([id, label]) => (
          <a key={id} href={`#s-${id}`} onClick={(e) => (e.preventDefault(), document.getElementById(`s-${id}`)?.scrollIntoView({ behavior: "smooth", block: "start" }))}>
            {label}
          </a>
        ))}
      </nav>

      <div id="s-look" />
      <Card icon={Palette} title={`Оформление (${THEMES.length} тем)`}>
        <div className="row" style={{ justifyContent: "space-between", marginBottom: 10 }}>
          <input
            className="input"
            style={{ maxWidth: 280 }}
            aria-label="Поиск темы"
            placeholder="Поиск темы (Киото, Неон, Норд…)"
            value={themeQuery}
            onChange={(e) => setThemeQuery(e.target.value)}
          />
          {themeQuery ? (
            <button type="button" className="btn ghost sm" onClick={() => setThemeQuery("")}>
              Сбросить ({THEMES.filter((t) => `${t.name} ${t.desc}`.toLowerCase().includes(themeQuery.trim().toLowerCase())).length})
            </button>
          ) : null}
        </div>
        <div className="theme-tiles settings-themes" role="radiogroup" aria-label="Тема">
          {THEMES.filter((t) => !themeQuery.trim() || `${t.name} ${t.desc}`.toLowerCase().includes(themeQuery.trim().toLowerCase())).map((t) => (
            <button key={t.id} role="radio" aria-checked={s.theme === t.id} aria-label={t.name} className="theme-tile" onClick={() => set({ theme: t.id })}>
              <ThemeMock t={t} height={86} />
              <span>
                {t.name} <span className="dim">· {t.desc}</span>
              </span>
            </button>
          ))}
        </div>
        <Row title="Своя тема" desc="Выберите акцент и фон — остальная палитра подберётся автоматически.">
          <div style={{ width: 340 }}>
            <CustomThemeEditor theme={s.theme} onChange={(id) => set({ theme: id })} />
          </div>
        </Row>
        <Row title="Случайная тема" desc="Ctrl+Shift+T — переключить на случайную в любом месте приложения.">
          <button className="btn sm" onClick={() => set({ theme: randomThemeId(s.theme) })}>Мне повезёт</button>
        </Row>
        <Row title="Фоновый эффект" desc="«Авто» — свой для каждой темы: волны, лепестки, снег, искры, звёзды, сияние.">
          <select className="select" aria-label="Фоновый эффект" value={s.effect} onChange={(e) => set({ effect: e.target.value })}>
            {[
              ["auto", "Авто (по теме)"],
              ["waves", "Шёлковые волны"],
              ["petals", "Лепестки"],
              ["snow", "Снег"],
              ["sparks", "Искры"],
              ["stars", "Звёзды"],
              ["aurora", "Северное сияние"],
              ["none", "Без эффекта"],
            ].map(([v, l]) => (
              <option key={v} value={v}>
                {l}
              </option>
            ))}
          </select>
        </Row>
        <Row title="Показывать эффект">
          <Switch label="Эффект" checked={s.waves} onChange={(v) => set({ waves: v })} />
        </Row>
        <Row title="Интенсивность волн">
          <div style={{ width: 220 }}>
            <Slider bare label="Интенсивность волн" min={0} max={1} step={0.05} value={s.waveIntensity} onChange={(v) => set({ waveIntensity: v })} />
          </div>
        </Row>
        <Row title={`Плотность панелей: ${Math.round(s.surfaceOpacity * 100)}%`} desc="Выше — панели плотнее и спокойнее, ниже — больше видно фон сквозь стекло.">
          <div style={{ width: 220 }}>
            <Slider bare label="Плотность панелей" min={0.5} max={1} step={0.02} value={s.surfaceOpacity} onChange={(v) => set({ surfaceOpacity: v })} />
          </div>
        </Row>
      </Card>

      <div id="s-ui" />
      <Card icon={LayoutGrid} title="Интерфейс">
        <Row title="Масштаб" desc="«Авто» увеличивает интерфейс на широких и ультраширокие мониторах.">
          <Segmented<number>
            label="Масштаб"
            value={s.uiScale}
            onChange={(v) => set({ uiScale: v })}
            options={[0, 0.9, 1, 1.15, 1.3, 1.5, 1.75].map((v) => ({ value: v, label: v === 0 ? "Авто" : `${Math.round(v * 100)}%` }))}
          />
        </Row>
        <Row title="Размер обложек">
          <Segmented<Settings["cardSize"]> label="Размер обложек" value={s.cardSize} onChange={(v) => set({ cardSize: v })} options={[{ value: "s", label: "S" }, { value: "m", label: "M" }, { value: "l", label: "L" }, { value: "xl", label: "XL" }]} />
        </Row>
        <Row title="Анимации">
          <Segmented<Settings["animations"]> label="Анимации" value={s.animations} onChange={(v) => set({ animations: v, reduceMotion: v === "none" })} options={[{ value: "full", label: "Полные" }, { value: "reduced", label: "Спокойные" }, { value: "none", label: "Выкл" }]} />
        </Row>
        <Row title="Стартовая страница">
          <Segmented<Settings["startPage"]> label="Стартовая страница" value={s.startPage} onChange={(v) => set({ startPage: v })} options={[{ value: "home", label: "Новинки" }, { value: "catalog", label: "Каталог" }, { value: "lists", label: "Списки" }]} />
        </Row>
      </Card>

      <div id="s-play" />
      <Card icon={PlayCircle} title="Просмотр и загрузка">
        <Row title="Качество по умолчанию">
          <Segmented<number> label="Качество" value={s.preferredQuality} onChange={(v) => set({ preferredQuality: v })} options={[2160, 1080, 720, 480, 360].map((q) => ({ value: q, label: q >= 2000 ? "4K" : `${q}p` }))} />
        </Row>
        <Row title="Автовоспроизведение следующей серии">
          <Switch label="Автовоспроизведение" checked={s.autoplayNext} onChange={(v) => set({ autoplayNext: v })} />
        </Row>
        <Row title="Предзагрузка следующих серий" desc="Пока вы смотрите, следующие серии скачиваются в фоне — переключение мгновенное.">
          <Segmented<number> label="Предзагрузка" value={s.prefetchCount} onChange={(v) => set({ prefetchCount: v })} options={[0, 1, 2, 3].map((n) => ({ value: n, label: n === 0 ? "Выкл" : String(n) }))} />
        </Row>
        <Row title="Предзагружать в максимальном качестве">
          <Switch label="Максимальное качество" checked={s.prefetchMaxQuality} onChange={(v) => set({ prefetchMaxQuality: v })} />
        </Row>
        <Row title={`Параллельных соединений: ${s.connections}`} desc="Видео качается кусками по нескольким соединениям одновременно — быстрее старт и перемотка.">
          <div style={{ width: 200 }}>
            <Slider bare label="Соединения" min={1} max={12} step={1} value={s.connections} onChange={(v) => set({ connections: v })} />
          </div>
        </Row>
        <Row title={`Пропуск опенинга: ${s.skipSeconds} с`}>
          <div style={{ width: 200 }}>
            <Slider bare label="Пропуск опенинга" min={30} max={150} step={5} value={s.skipSeconds} onChange={(v) => set({ skipSeconds: v })} />
          </div>
        </Row>
        <Row title={`Лимит кэша: ${s.cacheLimitGb} ГБ`} desc="Старые файлы удаляются автоматически.">
          <div style={{ width: 200 }}>
            <Slider bare label="Лимит кэша" min={2} max={100} step={1} value={s.cacheLimitGb} onChange={(v) => set({ cacheLimitGb: v })} />
          </div>
        </Row>
        <Row title={`Шаг перемотки: ${s.seekStep} с`} desc="Для J / L.">
          <div style={{ width: 220 }}>
            <Slider bare label="Шаг перемотки" min={2} max={60} step={1} value={s.seekStep} onChange={(v) => set({ seekStep: v })} />
          </div>
        </Row>
        <Row title="Пропускать опенинг автоматически" desc="Один раз в начале серии, на заданное число секунд.">
          <Switch label="Автопропуск опенинга (по кадрам, отмеченным в плеере)" checked={s.autoSkipOpening} onChange={(v) => set({ autoSkipOpening: v })} />
        </Row>
        <Row title="Превью кадров на полосе перемотки">
          <Switch label="Превью кадров" checked={s.seekPreview} onChange={(v) => set({ seekPreview: v })} />
        </Row>
        <Row title={`«Выключить свет»: ${Math.round(s.dimOpacity * 100)}%`} desc="Затемнение вокруг плеера (клавиша \\).">
          <div style={{ width: 220 }}>
            <Slider bare label="Затемнение" min={0.3} max={1} step={0.05} value={s.dimOpacity} onChange={(v) => set({ dimOpacity: v })} />
          </div>
        </Row>
        <Row title="Затемнять и другие мониторы">
          <Switch label="Другие мониторы" checked={s.dimOtherScreens} onChange={(v) => set({ dimOtherScreens: v })} />
        </Row>
        <Row title="Папка загрузок" desc={s.downloadsDir ?? "По умолчанию: Видео\\AniLib"}>
          <input className="input" style={{ width: 300 }} placeholder="C:\\Users\\…\\Videos\\AniLib" aria-label="Папка загрузок" defaultValue={s.downloadsDir ?? ""} onBlur={(e) => set({ downloadsDir: e.target.value.trim() || null })} />
        </Row>
      </Card>

      <div id="s-subs" />
      <Card icon={Captions} title="Субтитры">
        <SubtitlePreview style={s.subtitles} />
        <Row title="Показывать субтитры" desc="Включаются автоматически у озвучек типа «Субтитры». В плеере — клавиша V или меню.">
          <Switch label="Субтитры" checked={s.subtitles.enabled} onChange={(v) => setSub({ enabled: v })} />
        </Row>
        <Row title={`Размер: ${Math.round(s.subtitles.size * 1000) / 10}%`}>
          <div style={{ width: 220 }}>
            <Slider bare label="Размер субтитров" min={0.03} max={0.09} step={0.002} value={s.subtitles.size} onChange={(v) => setSub({ size: v })} />
          </div>
        </Row>
        <Row title="Положение">
          <Segmented<string> label="Положение" value={s.subtitles.position} onChange={(v) => setSub({ position: v })} options={[{ value: "bottom", label: "Снизу" }, { value: "top", label: "Сверху" }]} />
          <div style={{ width: 160 }}>
            <Slider bare label="Отступ" min={0} max={0.3} step={0.01} value={s.subtitles.margin} onChange={(v) => setSub({ margin: v })} />
          </div>
        </Row>
        <Row title="Фон">
          <Segmented<string> label="Фон" value={s.subtitles.background} onChange={(v) => setSub({ background: v })} options={[{ value: "shadow", label: "Обводка" }, { value: "box", label: "Плашка" }, { value: "glass", label: "Стекло" }, { value: "none", label: "Нет" }]} />
        </Row>
        <Row title="Анимация появления">
          <Segmented<string> label="Анимация" value={s.subtitles.animation} onChange={(v) => setSub({ animation: v })} options={[{ value: "none", label: "Нет" }, { value: "fade", label: "Плавно" }, { value: "pop", label: "Всплытие" }, { value: "slide", label: "Сдвиг" }, { value: "blur", label: "Размытие" }]} />
        </Row>
        <Row title="Подсветка текущего слова" desc="Слово, которое сейчас звучит, выделяется цветом (точно — если в субтитрах есть караоке-тайминги).">
          <Switch label="Подсветка текущего слова" checked={s.subtitles.karaoke} onChange={(v) => setSub({ karaoke: v })} />
          <Switch label="Появление по словам (как на YouTube)" checked={s.subtitles.reveal} onChange={(v) => setSub({ reveal: v })} />
        </Row>
        <Row title="Цвета">
          <label className="row" style={{ gap: 6 }}>
            Текст <input type="color" className="color" value={s.subtitles.color} onChange={(e) => setSub({ color: e.target.value })} />
          </label>
          <label className="row" style={{ gap: 6 }}>
            Подсветка <input type="color" className="color" value={s.subtitles.highlight} onChange={(e) => setSub({ highlight: e.target.value })} />
          </label>
        </Row>
        <Row title={`Толщина шрифта: ${s.subtitles.weight}`}>
          <div style={{ width: 220 }}>
            <Slider bare label="Толщина" min={400} max={900} step={100} value={s.subtitles.weight} onChange={(v) => setSub({ weight: v })} />
          </div>
        </Row>
        <Row title={`Синхронизация: ${s.subtitles.offset > 0 ? "+" : ""}${s.subtitles.offset.toFixed(2)} с`} desc="Если субтитры спешат или опаздывают. В плеере — меню субтитров.">
          <div style={{ width: 220 }}>
            <Slider bare label="Синхронизация" min={-3} max={3} step={0.05} value={s.subtitles.offset} onChange={(v) => setSub({ offset: v })} />
          </div>
        </Row>
      </Card>

      <div id="s-clips" />
      <Card icon={Clapperboard} title="Клипы">
        <Row title="Разрешение" desc="Вертикальный формат 9:16 для Shorts, Reels и TikTok.">
          <Segmented<number> label="Разрешение" value={s.clips.height} onChange={(v) => setClip({ height: v })} options={[1280, 1920, 2560].map((h) => ({ value: h, label: `${(h * 9) / 16}×${h}` }))} />
        </Row>
        <Row title="Кадров в секунду">
          <Segmented<number> label="FPS" value={s.clips.fps} onChange={(v) => setClip({ fps: v })} options={[{ value: 30, label: "30" }, { value: 60, label: "60" }]} />
        </Row>
        <Row title={`Битрейт: ${s.clips.bitrate} Мбит/с`} desc="Выше — качественнее и больше файл.">
          <div style={{ width: 220 }}>
            <Slider bare label="Битрейт" min={4} max={40} step={1} value={s.clips.bitrate} onChange={(v) => setClip({ bitrate: v })} />
          </div>
        </Row>
        <Row title="Переход по умолчанию">
          <Segmented<string> label="Переход" value={s.clips.transition} onChange={(v) => setClip({ transition: v })} options={[{ value: "none", label: "Нет" }, { value: "fade", label: "Затемнение" }, { value: "zoom", label: "Зум" }, { value: "blur", label: "Размытие" }]} />
        </Row>
        <Row title="Подпись: название, серия, озвучка, качество">
          <Switch label="Подпись" checked={s.clips.watermark} onChange={(v) => setClip({ watermark: v })} />
        </Row>
        <Row title="Вшивать субтитры">
          <Switch label="Субтитры в клипах" checked={s.clips.subtitles} onChange={(v) => setClip({ subtitles: v })} />
        </Row>
        <Row title="Размытый фон под кадром">
          <Switch label="Размытый фон" checked={s.clips.blurFill} onChange={(v) => setClip({ blurFill: v })} />
        </Row>
        <Row title="Папка клипов" desc={clipsDir.data ?? "…"}>
          <input className="input" style={{ width: 300 }} placeholder="По умолчанию: Видео\\AniLib\\Клипы" aria-label="Папка клипов" defaultValue={s.clips.dir ?? ""} onBlur={(e) => setClip({ dir: e.target.value.trim() || null })} />
        </Row>
      </Card>

      <div id="s-parallax" />
      <Card icon={Sparkles} title="3D-параллакс, апскейл и дорисовка фона">
        <Row
          title="Ускорение нейросетей и шейдеров"
          desc={mt.data?.computeBackend ? `Активный конвейер: ${mt.data.computeBackend}. Приоритет отдаётся GPU, с автоматическим фолбэком на многопоточный CPU.` : "Определяю вычислительный конвейер…"}
        >
          <Switch label="Приоритет GPU" checked={s.parallax.preferGpu} onChange={(v) => setParallax({ preferGpu: v })} />
        </Row>
        <Row
          title="Базовая мини-модель 3D-глубины (Depth Anything V2)"
          desc={
            mt.isPending
              ? "Проверяю…"
              : baseDepthInstalled
                ? `Установлена ${depthMiniState?.installed && !depthState?.installed ? "квантизированная мини-модель FP16" : "модель Depth Anything V2"} (${formatBytes((depthState?.bytes || depthMiniState?.bytes) ?? 0)}). Быстро запускает все 4 3D-режима даже на слабых ПК.`
                : "Сверхлёгкая базовая модель (~50 МБ FP16 или ~99 МБ FP32) для мгновенной генерации 3D-сцен и фолбэка."
          }
        >
          {baseDepthInstalled ? (
            <span className="chip on">
              <CheckCircle2 size={14} /> Установлена
            </span>
          ) : (
            <>
              <button className="btn sm primary" disabled={depthProgress !== null || mt.data?.downloading} onClick={() => void downloadDepthMini()}>
                {depthProgress?.id === "depth-mini" ? <Loader2 size={14} className="spin" /> : <Download size={14} />} Мини FP16 (~50 МБ)
              </button>
              <button className="btn sm" disabled={depthProgress !== null || mt.data?.downloading} onClick={() => void downloadDepth()}>
                {depthProgress?.id === "depth" ? <Loader2 size={14} className="spin" /> : <Download size={14} />} Полная (~99 МБ)
              </button>
            </>
          )}
        </Row>
        <Row
          title="Microsoft MoGe-2 Normal FP16 (от авторов TRELLIS)"
          desc={
            mt.isPending
              ? "Проверяю…"
              : mogeInstalled
                ? `Установлена MoGe-2 FP16 (${formatBytes(mogeState?.bytes ?? 0)}): строит честное метрическое 3D-облако (X,Y,Z), угол камеры FOV, 3D-нормали и маску границ.`
                : "Рекомендуемая 3D-модель (~200 МБ FP16) для режимов 1, 2 и 4: предсказывает реальные 3D-координаты, нормали поверхности и границы окклюзии."
          }
        >
          {mogeInstalled ? (
            <span className="chip on">
              <CheckCircle2 size={14} /> Установлена
            </span>
          ) : (
            <button className="btn sm primary" disabled={depthProgress !== null || mt.data?.downloading} onClick={() => void downloadMoge()}>
              {depthProgress?.id === "moge" ? <Loader2 size={14} className="spin" /> : <Download size={14} />} Скачать MoGe-2 (~200 МБ)
            </button>
          )}
        </Row>
        <Row
          title="TripoSR Image-to-3D (Triplane NeRF для 3D-фигурок)"
          desc={
            mt.isPending
              ? "Проверяю…"
              : triposrInstalled
                ? `Установлена TripoSR (${formatBytes(triposrState?.bytes ?? 0)}): реконструирует объёмный 3D-профиль главного персонажа на странице тайтла в режиме 3.`
                : "Опциональная Triplane 3D-модель (~1.6 ГБ) для режима 3 («3D-фигурка»). Без неё режим 3 работает мгновенно на гибридном аниме-скульпторе."
          }
        >
          {triposrInstalled ? (
            <span className="chip on">
              <CheckCircle2 size={14} /> Установлена
            </span>
          ) : (
            <>
              <span className="chip">Гибридный 3D-скульптор</span>
              <button className="btn sm" disabled={depthProgress !== null || mt.data?.downloading} onClick={() => void downloadTriposr()}>
                {depthProgress?.id === "triposr" ? <Loader2 size={14} className="spin" /> : <Download size={14} />} Скачать TripoSR (~1.6 ГБ)
              </button>
            </>
          )}
        </Row>
        <Row
          title="Аниме-апскейлер (Real-ESRGAN AnimeVideo-v3)"
          desc={
            mt.isPending
              ? "Проверяю…"
              : upscaleInstalled
                ? `Компактная нейросеть SRVGG (${formatBytes(upscaleState?.bytes ?? 0)}) + бикубический CAS-шейдер устраняют мыло при 3D-повороте.`
                : "Лёгкая и быстрая нейросеть под аниме-арт (~2.5 МБ, летает даже на слабых ПК). Повышает чёткость контуров и убирает мыло."
          }
        >
          {upscaleInstalled ? (
            <span className="chip on">
              <CheckCircle2 size={14} /> Установлена
            </span>
          ) : (
            <>
              <span className="chip">
                <XCircle size={14} /> Нет
              </span>
              <button className="btn sm" disabled={depthProgress !== null || mt.data?.downloading} onClick={() => void downloadUpscale()}>
                {depthProgress?.id === "upscale" ? <Loader2 size={14} className="spin" /> : <Download size={14} />} Скачать (~2.5 МБ)
              </button>
            </>
          )}
        </Row>
        <Row
          title="Мини-модель решений D3-Edge (D3-Omni family)"
          desc={
            mt.isPending
              ? "Проверяю…"
              : decideInstalled
                ? `Модель D3-Edge (${formatBytes(decideState?.bytes ?? 0)}) установлена и калибрует выбор режима 3D-сцены (логотип / крупный портрет / многоплановая сцена).`
                : "Опциональная мультимодальная модель vllm-sr/d3-edge (~1.2 ГБ). Встроенный классификатор сцены работает мгновенно и без неё, подбирая режим под каждый постер."
          }
        >
          {decideInstalled ? (
            <span className="chip on">
              <CheckCircle2 size={14} /> Установлена
            </span>
          ) : (
            <>
              <span className="chip">Встроенный авто-режим</span>
              <button className="btn sm" disabled={depthProgress !== null || mt.data?.downloading} onClick={() => void downloadDecide()}>
                {depthProgress?.id === "decide" ? <Loader2 size={14} className="spin" /> : <Download size={14} />} Скачать D3-Edge
              </button>
            </>
          )}
        </Row>
        {depthProgress && (
          <div className="stack" style={{ gap: 6, padding: "4px 0 8px" }}>
            <div className="progress">
              <i style={{ width: `${Math.round(depthProgress.overall * 100)}%` }} />
            </div>
            <div className="dim" style={{ fontSize: 12 }}>
              {depthProgress.received > 0
                ? `${
                    depthProgress.id === "upscale"
                      ? "Real-ESRGAN AnimeVideo-v3"
                      : depthProgress.id === "decide"
                        ? "D3-Edge"
                        : depthProgress.id === "moge"
                          ? "Microsoft MoGe-2 FP16"
                          : depthProgress.id === "triposr"
                            ? "TripoSR Image-to-3D"
                            : "Depth Anything V2"
                  }: ${formatBytes(depthProgress.received)}${depthProgress.total ? ` из ${formatBytes(depthProgress.total)}` : ""} (${Math.round(depthProgress.overall * 100)}%)`
                : "Подготовка загрузки модели…"}
            </div>
          </div>
        )}
        <Row title="Включить 3D-параллакс обложек" desc="Обычные обложки грузятся мгновенно и бесшовно оживают в 3D при движении мыши по окну.">
          <Switch label="Параллакс" checked={s.parallax.enabled} onChange={(v) => setParallax({ enabled: v })} />
        </Row>
        <Row
          title="Плавное авто-движение 3D без мыши"
          desc="Когда курсор не двигается или находится вне окна, постеры и кадры на паузе мягко дышат по плавной 3D-орбите."
        >
          <Switch label="Авто-движение" checked={s.parallax.autoMotion ?? true} onChange={(v) => setParallax({ autoMotion: v })} />
        </Row>
        <Row title="Быстрые пресеты 3D" desc="Одним нажатием подстраивает глубину, сдвиг, натяжение и авто-орбиту под комфорт глаз.">
          <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
            <button
              type="button"
              className="btn sm"
              onClick={() => setParallax({ enabled: true, intensity: 0.42, shift: 12, tension: 0.35, autoMotion: true })}
            >
              Мягкий
            </button>
            <button
              type="button"
              className="btn sm"
              onClick={() => setParallax({ enabled: true, intensity: 0.6, shift: 18, tension: 0.55, autoMotion: true })}
            >
              Сбалансированный
            </button>
            <button
              type="button"
              className="btn sm"
              onClick={() => setParallax({ enabled: true, intensity: 0.85, shift: 28, tension: 0.72, autoMotion: true })}
            >
              Объёмный 3D
            </button>
            <button
              type="button"
              className="btn sm"
              onClick={() => setParallax({ enabled: true, intensity: 0.5, shift: 14, tension: 0.3, autoMotion: true, pausedVideo: false })}
            >
              Только обложки
            </button>
          </div>
        </Row>
        <div className="setting" style={{ flexDirection: "column", alignItems: "stretch", gap: 10 }}>
          <div>
            <div className="setting-title">Тестовая лаборатория 3D-режимов (выберите архитектуру на лету)</div>
            <div className="setting-desc">
              Все 4 3D-архитектуры адаптированы под аниме-рисовку (без распила персонажей и растянутых лиц) и переключаются мгновенно.
            </div>
          </div>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))", gap: 8 }} role="radiogroup" aria-label="Режим 3D">
            {(
              [
                [
                  "moge3d",
                  "1 · MoGe-2 3D-облако",
                  "Метрическое 3D-облако точек (X,Y,Z) + FOV камеры и отсечение границ без растяжек.",
                ],
                [
                  "gsplat3d",
                  "2 · Flash3D Splatting",
                  "Двухслойный 3D Gaussian Splatting в WebGL2 с отдельным слоем 3D-гауссиан за силуэтами.",
                ],
                [
                  "figure3d",
                  "3 · 3D-фигурка (TripoSR)",
                  "Выделенная объёмная 3D-фигурка персонажа с фаской и живой 3D-тенью над диорамой фона.",
                ],
                [
                  "combo3d",
                  "4 · Комбо: MoGe + 3DGS + Свет",
                  "MoGe-2 геометрия + 3DGS задник + живой аниме Rim-Light и блики волос по 3D-нормалям.",
                ],
                [
                  "parallax2d",
                  "Классика · 2.5D",
                  "Лёгкий 16-шаговый 2.5D ray-march шейдер для сравнения с полноценными 3D-режимами.",
                ],
              ] as ReadonlyArray<[ParallaxRenderMode, string, string]>
            ).map(([val, title, hint]) => {
              const cur = (s.parallax.renderMode === "scene3d" ? "moge3d" : s.parallax.renderMode) ?? "moge3d";
              const active = cur === val;
              return (
                <button
                  key={val}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  onClick={() => setParallax({ renderMode: val })}
                  className="theme-tile"
                  style={{
                    textAlign: "left",
                    padding: "10px 12px",
                    display: "flex",
                    flexDirection: "column",
                    gap: 4,
                    borderColor: active ? "var(--accent)" : undefined,
                  }}
                >
                  <span style={{ fontWeight: 600, fontSize: 13 }}>{title}</span>
                  <span className="dim" style={{ fontSize: 11.5, lineHeight: 1.35 }}>
                    {hint}
                  </span>
                </button>
              );
            })}
          </div>
        </div>
        <Row title="Параллакс превью серий" desc="Отдельно включает компактно кэшируемый 3D-эффект на миниатюрах серий на странице тайтла и в плеере.">
          <Switch label="Превью серий" checked={s.parallax.episodeThumbs} onChange={(v) => setParallax({ episodeThumbs: v })} />
        </Row>
        <Row title="3D-параллакс серии на паузе" desc="Когда серия поставлена на паузу, текущий кадр плавно обретает 3D-глубину при движении мыши и мгновенно исчезает при продолжении просмотра.">
          <Switch label="Серия на паузе" checked={s.parallax.pausedVideo} onChange={(v) => setParallax({ pausedVideo: v })} />
        </Row>
        <Row title="Умная глубина и дорисовка фона" desc="Отделяет персонажа от фона со стабилизацией пропорций лиц/голов и дорисовывает фон за силуэтом.">
          <Switch label="Карта глубины" checked={s.parallax.useDepth} onChange={(v) => setParallax({ useDepth: v })} />
        </Row>
        <Row title="Аниме-апскейл и защита от мыла" desc="Быстрый нейросетевой апскейл низких превью + 5-tap бикубическая Catmull-Rom фильтрация и CAS без нарушения пропорций.">
          <Switch label="Аниме-апскейл" checked={s.parallax.upscale} onChange={(v) => setParallax({ upscale: v })} />
        </Row>
        <Row
          title="ИИ-подбор слоёв, эффектов и натяжения"
          desc="Делит сцену на 4 дискретных аниме-слоя (фон / второй план / герой / передний реквизит) без распила фигур и подбирает эффект под каждый постер (неон, тёплый блик, голография, межслойная тень)."
        >
          <Switch label="Авто-эффекты ИИ" checked={s.parallax.autoEffects ?? true} onChange={(v) => setParallax({ autoEffects: v })} />
        </Row>
        <Row
          title={`Натяжение и упругость слоёв: ${Math.round((s.parallax.tension ?? 0.55) * 100)}%`}
          desc="Низкое — мягкое плавающее скольжение портретов; высокое — упругая пружина с живым откликом слоёв."
        >
          <div style={{ width: 220 }}>
            <Slider bare label="Натяжение параллакса" min={0} max={1} step={0.05} value={s.parallax.tension ?? 0.55} onChange={(v) => setParallax({ tension: v })} />
          </div>
        </Row>
        <Row title={`Интенсивность: ${Math.round(s.parallax.intensity * 100)}%`}>
          <div style={{ width: 220 }}>
            <Slider bare label="Интенсивность параллакса" min={0} max={1} step={0.02} value={s.parallax.intensity} onChange={(v) => setParallax({ intensity: v })} />
          </div>
        </Row>
        <Row title={`Амплитуда: ${Math.round(s.parallax.shift)} px`} desc="Максимальное смещение обложки при уходе курсора к краю.">
          <div style={{ width: 220 }}>
            <Slider bare label="Амплитуда параллакса" min={0} max={60} step={1} value={s.parallax.shift} onChange={(v) => setParallax({ shift: v })} />
          </div>
        </Row>
      </Card>

      <Card icon={PlayCircle} title="Сакуга-движок v3 · Плавная анимация без гостинга (FSR + Anime4K)">
        <Row
          title="Включить Сакуга-движок в видеоплеере"
          desc="Распознаёт дубли кадров в аниме-рисовке (12 -> 60+ fps), сглаживает 3-этапный поток и отсекает ореолы гостинга на контурах."
        >
          <Switch label="Сакуга-движок" checked={s.sakuga.enabled} onChange={(v) => setSakuga({ enabled: v })} />
        </Row>
        <Row
          title={`Генерация промежуточных кадров (FSR Motion): ${Math.round(s.sakuga.interpolation * 100)}%`}
          desc="Синтезирует плавные фазы между реальными рисунками анимации, автоматически отключаясь на резких склейках."
        >
          <div style={{ width: 220 }}>
            <Slider bare label="Плавность кадров Сакуга" min={0} max={1} step={0.05} value={s.sakuga.interpolation} onChange={(v) => setSakuga({ interpolation: v })} />
          </div>
        </Row>
        <Row
          title={`Аниме-нейрорендеринг линий (Anime4K + FSR RCAS): ${Math.round(s.sakuga.upscale * 100)}%`}
          desc="Утончает контуры рисовки и повышает чёткость видеопотока до нативного разрешения экрана без ореолов."
        >
          <div style={{ width: 220 }}>
            <Slider bare label="Нейрорендеринг линий Сакуга" min={0} max={1} step={0.05} value={s.sakuga.upscale} onChange={(v) => setSakuga({ upscale: v })} />
          </div>
        </Row>
      </Card>

      <Card icon={Sparkles} title="D3-Omni · Умные фичи просмотра (в реальном времени)">
        <Row
          title="D3 Action Boost (чёткость динамичных сцен)"
          desc="Автоматически усиливает резкость туши Anime4K именно в быстрых экшен-эпизодах, не перешарпливая спокойные планы."
        >
          <Switch label="Action Boost" checked={s.d3Smart?.actionBoost ?? true} onChange={(v) => setD3Smart({ actionBoost: v })} />
        </Row>
        <Row
          title="D3 Flash Guard (защита глаз от вспышек)"
          desc="Мягко компрессирует резкие белые строб-вспышки на экране без затемнения обычных кадров."
        >
          <Switch label="Flash Guard" checked={s.d3Smart?.flashGuard ?? true} onChange={(v) => setD3Smart({ flashGuard: v })} />
        </Row>
        <Row
          title="D3 Ambilight (живая подсветка вокруг плеера)"
          desc="Синхронизирует мягкое фоновое свечение рамки плеера с основной палитрой текущей сцены аниме."
        >
          <Switch label="Ambilight" checked={s.d3Smart?.ambilight ?? true} onChange={(v) => setD3Smart({ ambilight: v })} />
        </Row>
      </Card>

      <div id="s-store" />
      <Card icon={HardDrive} title="Хранилище и уведомления">
        <Row title={s.cacheMaxAgeDays ? `Удалять непросмотренный кэш через ${s.cacheMaxAgeDays} дн.` : "Автоочистка кэша выключена"}>
          <div style={{ width: 220 }}>
            <Slider bare label="Автоочистка" min={0} max={120} step={1} value={s.cacheMaxAgeDays} onChange={(v) => set({ cacheMaxAgeDays: v })} />
          </div>
        </Row>
        <Row title={`Кэш обложек: ${s.imageCacheMb} МБ`}>
          <div style={{ width: 220 }}>
            <Slider bare label="Кэш обложек" min={128} max={8192} step={128} value={s.imageCacheMb} onChange={(v) => set({ imageCacheMb: v })} />
          </div>
        </Row>
        <Row title="Уведомлять, когда сезон скачан">
          <Switch label="Уведомления" checked={s.notifyDownloads} onChange={(v) => set({ notifyDownloads: v })} />
        </Row>
      </Card>

      <div id="s-ocr" />
      <Card icon={ScanText} title="Распознавание надписей (OCR)">
        <Row
          title="Состояние"
          desc={
            ocr.data
              ? ocr.data.supported
                ? `Установлены языки: ${ocr.data.installed.join(", ") || "—"}`
                : "OCR доступен только в Windows 10/11"
              : "Проверяю…"
          }
        >
          {ocr.data?.japanese ? <span className="chip on"><CheckCircle2 size={14} /> Японский</span> : <span className="chip"><XCircle size={14} /> Японский</span>}
          {ocr.data?.english ? <span className="chip on"><CheckCircle2 size={14} /> Английский</span> : <span className="chip"><XCircle size={14} /> Английский</span>}
        </Row>
        {ocr.data && !ocr.data.japanese && (
          <div className="setting-desc" style={{ padding: "4px 0 12px", userSelect: "text" }}>
            Чтобы распознавать японский, установите языковой компонент OCR: Параметры → Время и язык → Язык и регион → Добавить язык → «Японский» (достаточно компонента распознавания), либо в PowerShell от администратора:
            <div className="code" style={{ marginTop: 6, display: "inline-block" }}>Add-WindowsCapability -Online -Name "Language.OCR~~~ja-JP~0.0.1.0"</div>
          </div>
        )}
        <Row title="Языки распознавания">
          {(["ja", "en"] as const).map((l) => (
            <button
              key={l}
              className={`chip ${s.ocr.langs.includes(l) ? "on" : ""}`}
              onClick={() => set({ ocr: { ...s.ocr, langs: s.ocr.langs.includes(l) ? s.ocr.langs.filter((x) => x !== l) : [...s.ocr.langs, l] } })}
            >
              {l === "ja" ? "Японский" : "Английский"}
            </button>
          ))}
        </Row>
        <Row title={`Частота: раз в ${s.ocr.intervalMs} мс`} desc="Неизменившиеся кадры пропускаются мгновенно.">
          <div style={{ width: 200 }}>
            <Slider bare label="Интервал OCR" min={300} max={3000} step={100} value={s.ocr.intervalMs} onChange={(v) => set({ ocr: { ...s.ocr, intervalMs: v } })} />
          </div>
        </Row>
        <Row title={`Игнорировать низ кадра: ${Math.round(s.ocr.ignoreBottom * 100)}%`} desc="Чтобы не переводить уже вшитые русские субтитры.">
          <div style={{ width: 200 }}>
            <Slider bare label="Игнорировать низ" min={0} max={0.4} step={0.01} value={s.ocr.ignoreBottom} onChange={(v) => set({ ocr: { ...s.ocr, ignoreBottom: v } })} />
          </div>
        </Row>
        <Row title="Переводить автоматически">
          <Switch label="Перевод" checked={s.ocr.autoTranslate} onChange={(v) => set({ ocr: { ...s.ocr, autoTranslate: v } })} />
        </Row>
      </Card>

      <Card icon={Languages} title="Перевод надписей">
        <MtCard translator={s.translator} onEngine={(engine) => (setTr({ ...tr, engine }), set({ translator: { ...s.translator, engine } }))} />
      </Card>

      {s.translator.engine === "external" && <Card icon={Server} title="Внешний сервер модели">
        <div className="setting-desc" style={{ marginBottom: 8, userSelect: "text" }}>
          Любой локальный OpenAI-совместимый сервер: Ollama, LM Studio, llama.cpp.
        </div>
        <Row title="Адрес сервера">
          <input className="input" style={{ width: 280 }} aria-label="Адрес сервера" value={tr.endpoint} onChange={(e) => setTr({ ...tr, endpoint: e.target.value })} />
        </Row>
        <Row title="Модель">
          <input className="input" style={{ width: 280 }} aria-label="Модель" list="models" value={tr.model} onChange={(e) => setTr({ ...tr, model: e.target.value })} />
          <datalist id="models">{trStatus?.models.map((m) => <option key={m} value={m} />)}</datalist>
        </Row>
        <Row title="Язык перевода">
          <select className="select" aria-label="Язык перевода" value={tr.targetLang} onChange={(e) => setTr({ ...tr, targetLang: e.target.value })}>
            {["Russian", "English", "Ukrainian", "Belarusian", "Kazakh"].map((l) => (
              <option key={l} value={l}>
                {l}
              </option>
            ))}
          </select>
        </Row>
        <div className="row" style={{ marginTop: 12 }}>
          <button className="btn" disabled={testing} onClick={() => void testTranslator()}>
            {testing ? <Loader2 size={15} className="spin" /> : <Server size={15} />} Проверить
          </button>
          <button className="btn primary" onClick={() => (set({ translator: tr }), toast.show("Переводчик сохранён", "success"))}>
            Сохранить
          </button>
          {trStatus && (
            <span className={trStatus.reachable && trStatus.modelFound ? "" : "dim"} style={{ color: trStatus.reachable ? (trStatus.modelFound ? "var(--success)" : "var(--warning)") : "var(--danger)" }}>
              {trStatus.reachable ? (trStatus.modelFound ? "Сервер и модель доступны" : `Сервер доступен, модели «${tr.model}» нет`) : `Сервер недоступен`}
            </span>
          )}
        </div>
      </Card>}

      <div id="s-keys" />
      <Card icon={Keyboard} title="Горячие клавиши приложения">
        <div style={{ display: "grid", gridTemplateColumns: "repeat(2, 1fr)", gap: "6px 24px" }}>
          {APP_SHORTCUTS.map(([k, d]) => (
            <div key={k} className="row" style={{ justifyContent: "space-between" }}>
              <span className="muted">{d}</span>
              <span className="kbd">{k}</span>
            </div>
          ))}
        </div>
      </Card>
      <Card icon={Keyboard} title="Горячие клавиши плеера">
        <div style={{ display: "grid", gridTemplateColumns: "repeat(2, 1fr)", gap: "6px 24px" }}>
          {SHORTCUTS.map(([k, d]) => (
            <div key={k} className="row" style={{ justifyContent: "space-between" }}>
              <span className="muted">{d}</span>
              <span className="kbd">{k}</span>
            </div>
          ))}
        </div>
      </Card>

      <div id="s-acc" />
      <Card icon={UserRound} title="Аккаунт">
        <Row title="Мастер первичной настройки" desc="Заново пройти шаги выбора темы, авторизации AniLib, превью 3D и загрузки ИИ-моделей.">
          <button type="button" className="btn sm" onClick={() => window.dispatchEvent(new CustomEvent("anilib:open-onboarding"))}>
            Открыть мастер
          </button>
        </Row>
        {user ? (
          <Row title={user.username} desc={`ID ${user.id}`}>
            <button className="btn danger" onClick={() => void logout()}>
              <LogOut size={15} /> Выйти
            </button>
          </Row>
        ) : (
          <Row title="Вы не вошли" desc="Вход нужен для списков и собственных плееров AniLib (прямое видео, загрузки, OCR).">
            <button className="btn primary" onClick={() => setDialogOpen(true)}>
              Войти
            </button>
          </Row>
        )}
      </Card>
    </div>
  );
}
