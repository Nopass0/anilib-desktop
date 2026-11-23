/**
 * Sound panel on the watch page: EQ presets, 10-band equaliser, stereo width, loudness
 * normalisation and boost. Changes apply live and are saved to settings.
 * @module player/AudioPanel
 */
import { RotateCcw } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";
import { Slider } from "../components/Slider";
import { Switch } from "../components/ui";
import type { AudioSettings } from "../lib/types";
import { applyEqPreset, EQ_BANDS, EQ_PRESETS } from "./audio";

/** Props. */
export interface AudioPanelProps {
  audio: AudioSettings;
  onChange: (a: AudioSettings) => void;
}

/**
 * Formats a band frequency.
 * @param f Hz.
 */
export function bandLabel(f: number): string {
  return f >= 1000 ? `${f / 1000}k` : String(f);
}

/**
 * Panel component.
 * @param props Component props.
 */
export function AudioPanel({ audio, onChange }: AudioPanelProps): ReactNode {
  const custom = (patch: Partial<AudioSettings>): void => onChange({ ...audio, ...patch, enabled: true, preset: "custom" });
  return (
    <div className="audio-panel">
      <div className="row wrap" style={{ gap: 6 }}>
        <span className="muted" style={{ marginRight: 4 }}>
          Звук
        </span>
        {EQ_PRESETS.map((p) => (
          <button key={p.id} className={`chip ${audio.enabled && audio.preset === p.id ? "on" : ""}`} onClick={() => onChange(applyEqPreset(audio, p.id))}>
            {p.name}
          </button>
        ))}
        <span className="spacer" />
        <Switch label="Обработка звука" checked={audio.enabled} onChange={(v) => onChange({ ...audio, enabled: v })} />
      </div>
      <div className={`eq ${audio.enabled ? "" : "off"}`} role="group" aria-label="Эквалайзер">
        {EQ_BANDS.map((f, i) => {
          const g = audio.gains[i] ?? 0;
          return (
            <label key={f} className="eq-band">
              <span className="eq-val">{g > 0 ? `+${g.toFixed(1)}` : g.toFixed(1)}</span>
              <input
                type="range"
                className="eq-slider"
                min={-12}
                max={12}
                step={0.5}
                value={g}
                aria-label={`${bandLabel(f)} Гц`}
                style={{ "--fill": `${((g + 12) / 24) * 100}%` } as CSSProperties}
                onChange={(e) => {
                  const gains = [...audio.gains];
                  gains[i] = Number(e.target.value);
                  custom({ gains });
                }}
              />
              <span className="eq-freq">{bandLabel(f)}</span>
            </label>
          );
        })}
      </div>
      <div className="filter-grid">
        <Slider label="Ширина стерео" min={0} max={2} step={0.05} value={audio.stereoWidth} format={(v) => (v < 0.05 ? "моно" : `${Math.round(v * 100)}%`)} onChange={(v) => custom({ stereoWidth: v })} />
        <Slider label="Усиление" min={0} max={12} step={0.5} value={audio.boost} format={(v) => `+${v} дБ`} onChange={(v) => custom({ boost: v })} />
        <label className="row" style={{ alignSelf: "end", gap: 10 }}>
          <Switch label="Выравнивание громкости" checked={audio.normalize} onChange={(v) => custom({ normalize: v })} />
          <span>Выравнивание громкости</span>
        </label>
        <button className="btn ghost sm" style={{ alignSelf: "end", justifySelf: "start" }} onClick={() => onChange(applyEqPreset({ ...audio, normalize: false, boost: 0 }, "flat"))}>
          <RotateCcw size={13} /> Сбросить
        </button>
      </div>
    </div>
  );
}
