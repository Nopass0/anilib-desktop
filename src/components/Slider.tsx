/**
 * Styled range slider with label, value pill and gradient fill up to the thumb.
 * @module components/Slider
 */
import type { CSSProperties, ReactNode } from "react";

/** Props. */
export interface SliderProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  /** Formats the value pill. */
  format?: (v: number) => string;
  onChange: (v: number) => void;
  /** Hide the label row (compact). */
  bare?: boolean;
}

/**
 * Fill percentage of a value within a range.
 * @param value Current value.
 * @param min Minimum.
 * @param max Maximum.
 * @returns `0..100`.
 */
export function fillPercent(value: number, min: number, max: number): number {
  if (max <= min) return 0;
  return Math.min(100, Math.max(0, ((value - min) / (max - min)) * 100));
}

/**
 * Slider component.
 * @param props Component props.
 */
export function Slider({ label, value, min, max, step = 0.01, format, onChange, bare = false }: SliderProps): ReactNode {
  const style = { "--fill": `${fillPercent(value, min, max)}%` } as CSSProperties;
  return (
    <label className="slider">
      {!bare && (
        <span className="slider-head">
          <span>{label}</span>
          <span className="slider-value">{format ? format(value) : value}</span>
        </span>
      )}
      <input type="range" min={min} max={max} step={step} value={value} aria-label={label} style={style} onChange={(e) => onChange(Number(e.target.value))} />
    </label>
  );
}
