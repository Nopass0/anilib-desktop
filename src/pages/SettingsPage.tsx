/**
 * Settings: appearance (themes, waves), playback, storage, OCR + local translator, shortcuts,
 * account.
 * @module pages/SettingsPage
 */
import { useQuery } from "@tanstack/react-query";
import { Captions, CheckCircle2, Clapperboard, HardDrive, Keyboard, Languages, LayoutGrid, Loader2, LogOut, Palette, PlayCircle, ScanText, Server, UserRound, XCircle } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { CustomThemeEditor, THEMES, ThemeMock } from "../components/ThemePicker";
import { randomThemeId } from "../lib/themes";
import { APP_SHORTCUTS } from "../components/GlobalHotkeys";
import { Segmented, Switch } from "../components/ui";
import { Slider } from "../components/Slider";
import { MtCard } from "../components/MtCard";
import { ipc, toAppError } from "../lib/ipc";
import type { Settings, TranslatorStatus } from "../lib/types";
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

/**
 * Live preview of the subtitle style over a sample frame.
 * @param props.style Subtitle style.
 */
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

/**
 * One settings row.
 * @param props.title Title.
 * @param props.desc Description.
 * @param props.children Control.
 */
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

/**
 * Card with a heading.
 * @param props.icon Icon component.
 * @param props.title Heading.
 * @param props.children Rows.
 */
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

/**
 * Settings page.
 */
export default function SettingsPage(): ReactNode {
  const { settings: s, update } = useSettings();
  const { user, logout, setDialogOpen } = useAuth();
  const toast = useToast();
  const ocr = useQuery({ queryKey: ["ocr-status"], queryFn: ipc.ocrStatus });
  const [tr, setTr] = useState(s.translator);
  const [trStatus, setTrStatus] = useState<TranslatorStatus | null>(null);
  const [testing, setTesting] = useState(false);

  /** Saves a patch. */
  const set = (patch: Partial<Settings>): void => void update(patch);
  /** Patches the subtitle style. */
  const setSub = (patch: Partial<Settings["subtitles"]>): void => set({ subtitles: { ...s.subtitles, ...patch } });
  /** Patches clip settings. */
  const setClip = (patch: Partial<Settings["clips"]>): void => set({ clips: { ...s.clips, ...patch } });
  const clipsDir = useQuery({ queryKey: ["clips-dir", s.clips.dir], queryFn: ipc.clipsDir });

  /** Tests the local model server with the edited config. */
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

  return (
    <div className="settings">
      <h1 className="h1">Настройки</h1>

      <nav className="settings-nav" aria-label="Разделы настроек">
        {[
          ["look", "Оформление"],
          ["ui", "Интерфейс"],
          ["play", "Просмотр"],
          ["subs", "Субтитры"],
          ["clips", "Клипы"],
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
      <Card icon={Palette} title="Оформление">
        <div className="theme-tiles settings-themes" role="radiogroup" aria-label="Тема">
          {THEMES.map((t) => (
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
