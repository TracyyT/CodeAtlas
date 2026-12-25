import type { KeyboardEvent, PointerEvent } from "react";

const MIN = 180;
const MAX = 560;

interface Props {
  label: string;
  value: number;
  /** Direction in which moving the handle makes the panel larger. */
  grow: "left" | "right";
  onChange: (value: number) => void;
}

export function Resizer({ label, value, grow, onChange }: Props) {
  const sign = grow === "right" ? 1 : -1;
  const apply = (next: number) => onChange(Math.round(Math.min(MAX, Math.max(MIN, next))));

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    const start = event.clientX;
    const handle = event.currentTarget;
    handle.setPointerCapture(event.pointerId);
    const move = (e: globalThis.PointerEvent) => apply(value + (e.clientX - start) * sign);
    const stop = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("lostpointercapture", stop);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("lostpointercapture", stop);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const step = { ArrowLeft: -16, ArrowRight: 16 }[event.key];
    if (step) apply(value + step * sign);
  };
  return (
    <div
      className="resizer"
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={value}
      aria-valuemin={MIN}
      aria-valuemax={MAX}
      onPointerDown={onPointerDown}
      onKeyDown={onKeyDown}
    />
  );
}
