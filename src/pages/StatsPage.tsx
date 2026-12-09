/**
 * "Статистика": how much and when you watch — totals, streaks, an activity heatmap, time of day
 * and the most watched titles. Everything is computed locally from the watch history.
 * @module pages/StatsPage
 */
import { useQuery } from "@tanstack/react-query";
import { CalendarDays, ChartColumn, Clock3, Flame, Film, ListChecks, Trophy, Tv } from "lucide-react";
import { useMemo, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { Img } from "../components/Img";
import { EmptyState, Skeleton } from "../components/ui";
import { ipc } from "../lib/ipc";
import { computeStats, formatDuration, heatLevel } from "../lib/stats";
import type { LucideIcon } from "lucide-react";

/** Weekday labels, Monday first. */
const WEEKDAYS = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];

/** Short month names. */
const MONTHS = ["янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];

/**
 * KPI tile.
 * @param props.icon Icon.
 * @param props.label Caption.
 * @param props.value Main value.
 * @param props.hint Secondary line.
 */
function Kpi({ icon: Icon, label, value, hint }: { icon: LucideIcon; label: string; value: string; hint?: string }): ReactNode {
  return (
    <div className="stat-kpi glass">
      <span className="stat-kpi-icon">
        <Icon size={17} />
      </span>
      <span className="stat-kpi-label">{label}</span>
      <span className="stat-kpi-value">{value}</span>
      {hint ? <span className="stat-kpi-hint">{hint}</span> : null}
    </div>
  );
}

/**
 * Vertical bar chart (hours / weekdays).
 * @param props.values Values.
 * @param props.labels Labels under bars (empty string hides one).
 * @param props.title Accessible name.
 */
function Bars({ values, labels, title }: { values: number[]; labels: string[]; title: string }): ReactNode {
  const max = Math.max(1, ...values);
  return (
    <div className="stat-bars" role="img" aria-label={title}>
      {values.map((v, i) => (
        <div key={i} className="stat-bar" title={`${labels[i] || i}: ${formatDuration(v)}`}>
          <i style={{ height: `${Math.max(v > 0 ? 4 : 0, (v / max) * 100)}%` }} />
          <span>{labels[i]}</span>
        </div>
      ))}
    </div>
  );
}

/**
 * Statistics page.
 */
export default function StatsPage(): ReactNode {
  const nav = useNavigate();
  const history = useQuery({ queryKey: ["history", "all"], queryFn: () => ipc.historyAll() });
  const stats = useMemo(() => computeStats(history.data ?? []), [history.data]);
  const maxDay = Math.max(0, ...stats.heatmap.map((d) => d.seconds));
  const weeks = useMemo(() => {
    const out: (typeof stats.heatmap)[] = [];
    for (let i = 0; i < stats.heatmap.length; i += 7) out.push(stats.heatmap.slice(i, i + 7));
    return out;
  }, [stats.heatmap]);
  const today = Date.now();

  return (
    <div className="stack" style={{ gap: 18 }}>
      <div className="toolbar" style={{ marginBottom: 0 }}>
        <span className="section-icon">
          <ChartColumn size={17} />
        </span>
        <h1 className="h1" style={{ margin: 0 }}>
          Статистика
        </h1>
        <span className="dim">по локальной истории просмотра</span>
      </div>

      {history.isPending && (
        <div className="stat-kpis">
          {Array.from({ length: 6 }, (_, i) => (
            <Skeleton key={i} h={96} radius={12} />
          ))}
        </div>
      )}

      {history.isSuccess && stats.episodes === 0 && (
        <EmptyState icon={ChartColumn} title="Пока пусто">
          Начните смотреть что-нибудь — здесь появятся часы просмотра, серии подряд и любимые тайтлы.
        </EmptyState>
      )}

      {stats.episodes > 0 && (
        <>
          <div className="stat-kpis">
            <Kpi icon={Clock3} label="Всего просмотрено" value={`≈ ${formatDuration(stats.totalSeconds)}`} hint={`за 7 дней: ${formatDuration(stats.weekSeconds)}`} />
            <Kpi icon={ListChecks} label="Серий досмотрено" value={String(stats.finished)} hint={`начато: ${stats.episodes}`} />
            <Kpi icon={Tv} label="Тайтлов" value={String(stats.titles)} />
            <Kpi icon={Flame} label="Дней подряд" value={String(stats.streak)} hint={`рекорд: ${stats.bestStreak}`} />
            <Kpi icon={CalendarDays} label="Активных дней" value={String(stats.activeDays)} hint={stats.activeDays ? `в среднем ${formatDuration(stats.totalSeconds / stats.activeDays)} в день` : undefined} />
            <Kpi icon={Film} label="Средняя серия" value={formatDuration(stats.totalSeconds / Math.max(1, stats.episodes))} />
          </div>

          <section className="glass stat-card">
            <div className="section-head">
              <h2 className="h2">Активность</h2>
              <span className="dim">последние {weeks.length} недель</span>
            </div>
            <div className="heatmap-wrap">
              <div className="heatmap-days">
                {WEEKDAYS.map((d, i) => (
                  <span key={d}>{i % 2 === 0 ? d : ""}</span>
                ))}
              </div>
              <div className="heatmap">
                {weeks.map((w, wi) => {
                  const first = w[0];
                  const month = first ? new Date(first.date).getMonth() : 0;
                  const prev = weeks[wi - 1]?.[0];
                  const showMonth = !prev || new Date(prev.date).getMonth() !== month;
                  return (
                    <div key={first?.key ?? wi} className="heatmap-col">
                      <span className="heatmap-month">{showMonth ? MONTHS[month] : ""}</span>
                      {w.map((d) => (
                        <i
                          key={d.key}
                          className={`heat heat-${heatLevel(d.seconds, maxDay)}${d.date > today ? " future" : ""}`}
                          title={`${new Date(d.date).toLocaleDateString("ru-RU", { day: "numeric", month: "long" })}: ${d.seconds ? formatDuration(d.seconds) : "нет просмотров"}`}
                        />
                      ))}
                    </div>
                  );
                })}
              </div>
            </div>
            <div className="heat-legend dim">
              меньше
              {[0, 1, 2, 3, 4].map((l) => (
                <i key={l} className={`heat heat-${l}`} />
              ))}
              больше
            </div>
          </section>

          <div className="stat-split">
            <section className="glass stat-card">
              <div className="section-head">
                <h2 className="h2">Время суток</h2>
              </div>
              <Bars title="Просмотр по часам" values={stats.byHour} labels={stats.byHour.map((_, h) => (h % 3 === 0 ? String(h) : ""))} />
            </section>
            <section className="glass stat-card">
              <div className="section-head">
                <h2 className="h2">Дни недели</h2>
              </div>
              <Bars title="Просмотр по дням недели" values={stats.byWeekday} labels={WEEKDAYS} />
            </section>
          </div>

          <section className="glass stat-card">
            <div className="section-head">
              <span className="section-icon">
                <Trophy size={16} />
              </span>
              <h2 className="h2">Больше всего времени</h2>
            </div>
            <div className="stat-top">
              {stats.top.slice(0, 10).map((t, i) => {
                const share = stats.top[0] ? t.seconds / stats.top[0].seconds : 0;
                return (
                  <button key={t.animeId} className="stat-top-row" onClick={() => void nav(`/title/${t.slugUrl}`)}>
                    <span className="stat-rank">{i + 1}</span>
                    <Img src={t.cover} className="stat-top-cover" priority="low" />
                    <span className="stat-top-main">
                      <span className="stat-top-title">{t.title}</span>
                      <span className="stat-top-bar">
                        <i style={{ width: `${Math.max(3, share * 100)}%` }} />
                      </span>
                    </span>
                    <span className="stat-top-meta">
                      <b>{formatDuration(t.seconds)}</b>
                      <span className="dim">{t.finished} сер.</span>
                    </span>
                  </button>
                );
              })}
            </div>
          </section>
        </>
      )}
    </div>
  );
}
