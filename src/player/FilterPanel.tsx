/**
 * Picture filter panel shown on the watch page: presets, detailed sliders, auto night mode.
 * Changes are applied live and saved to settings.
 * @module player/FilterPanel
 */
import { Moon, RotateCcw } from "lucide-react";
import type { ReactNode } from "react";
import { Slider } from "../components/Slider";
import { Switch } from "../components/ui";
import { applyPreset, isNight, KNOB_GROUPS, KNOBS, PRESETS, setKnob } from "../lib/videoFilter";
import type { VideoFilter } from "../lib/types";

/** Props. */
export interface FilterPanelProps {
  filter: VideoFilter;
  onChange: (f: VideoFilter) => void;
  /** Night preset is currently applied automatically. */
  autoNightActive: boolean;
}

/**
 * Panel component.
 * @param props Component props.
 */
export function FilterPanel({ filter, onChange, autoNightActive }: FilterPanelProps): ReactNode {
  return (
    <div className="filter-panel">
      <div className="filter-presets" role="radiogroup" aria-label="Пресеты изображения">
        {PRESETS.map((p) => (
          <button key={p.id} role="radio" aria-checked={filter.preset === p.id} className="preset" onClick={() => onChange(applyPreset(filter, p.id))} title={p.hint}>
            <span className={`preset-swatch preset-${p.id}`} />
            <span className="preset-name">{p.name}</span>
            <span className="preset-hint">{p.hint}</span>
          </button>
        ))}
      </div>
      <div className="filter-groups">
        {KNOB_GROUPS.map((g) => (
          <div key={g.title} className="filter-group">
            <div className="filter-group-title">{g.title}</div>
            {g.keys.map((key) => {
              const k = KNOBS.find((x) => x.key === key);
              return k ? <Slider key={k.key} label={k.label} min={k.min} max={k.max} step={k.step} value={filter[k.key] ?? 0} format={k.format} onChange={(v) => onChange(setKnob(filter, k.key, v))} /> : null;
            })}
          </div>
        ))}
      </div>
      <div className="row filter-foot">
        <Moon size={15} className="muted" />
        <span className="muted" style={{ flex: 1 }}>
          Ночной режим автоматически с 21:00 до 7:00
          {autoNightActive ? " · сейчас включён" : isNight(new Date()) && filter.enabled ? " · сейчас действует ваш фильтр" : ""}
        </span>
        <Switch label="Авто-ночь" checked={filter.autoNight} onChange={(v) => onChange({ ...filter, autoNight: v })} />
        <button className="btn ghost sm" onClick={() => onChange(applyPreset(filter, "off"))}>
          <RotateCcw size={13} /> Сбросить
        </button>
      </div>
    </div>
  );
}
