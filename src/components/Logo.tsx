/**
 * Brand mark: an ambient, softly glowing play button whose gradient continuously
 * shifts through cool/warm hues. No background plate — the mark is just the play shape.
 * @module components/Logo
 */
import { useId, type ReactNode } from "react";

/** Палитра «эмбиента». Первый и последний цвет совпадают — цикл бесшовный. */
const AMBIENT = ["#5eead4", "#60a5fa", "#a78bfa", "#f472b6", "#fbbf24", "#5eead4"];

/** Сдвиг палитры на `by` позиций (фазовый сдвиг анимации у каждого стопа). */
const rotate = (arr: readonly string[], by: number): string[] =>
  arr.map((_, i) => arr[(i + by) % arr.length] as string);

/** Контур кнопки Play (закруглённый треугольник). */
const PLAY =
  "M25 20.2c0-2.8 3-4.5 5.4-3.1l15 8.9c2.4 1.4 2.4 4.8 0 6.2l-15 8.9c-2.4 1.4-5.4-.3-5.4-3.1Z";

/** Масштабируем Play вокруг его собственного центра, чтобы он плотнее заполнял viewBox. */
const PLAY_TRANSFORM = "translate(35 32) scale(1.18) translate(-35 -32)";

/**
 * Logo component.
 * @param props.size Pixel size (square).
 * @param props.animated Gently pulse the ambient glow (splash screen).
 */
export function Logo({
  size = 28,
  animated = false,
}: {
  size?: number;
  animated?: boolean;
}): ReactNode {
  const id = useId().replace(/:/g, "");

  return (
    <svg className="logo" width={size} height={size} viewBox="0 0 64 64" aria-hidden>
      <defs>
        {/* переливающийся эмбиент-градиент для Play */}
        <linearGradient id={`${id}am`} x1="0" y1="0" x2="1" y2="1">
          {AMBIENT.map((color, i) => (
            <stop
              key={i}
              offset={`${(i / (AMBIENT.length - 1)) * 100}%`}
              stopColor={color}
            >
              <animate
                attributeName="stop-color"
                values={rotate(AMBIENT, i).join(";")}
                dur="8s"
                repeatCount="indefinite"
              />
            </stop>
          ))}
        </linearGradient>

        {/* мягкое свечение вокруг Play */}
        <filter id={`${id}glow`} x="-60%" y="-60%" width="220%" height="220%">
          <feGaussianBlur stdDeviation="2.4" result="blur" />
          <feMerge>
            <feMergeNode in="blur" />
            <feMergeNode in="SourceGraphic" />
          </feMerge>
          {animated ? (
            <animate
              attributeName="opacity"
              values="1;0.65;1"
              dur="1.8s"
              repeatCount="indefinite"
            />
          ) : null}
        </filter>
      </defs>

      <g transform={PLAY_TRANSFORM}>
        {/* кнопка Play с переливающимся градиентом и свечением */}
        <path d={PLAY} fill={`url(#${id}am)`} filter={`url(#${id}glow)`} />

        {/* лёгкий внутренний блик на Play для «стеклянности» */}
        <path
          d={PLAY}
          fill="none"
          stroke="rgba(255,255,255,0.35)"
          strokeWidth="0.8"
          strokeLinejoin="round"
        />
      </g>
    </svg>
  );
}
