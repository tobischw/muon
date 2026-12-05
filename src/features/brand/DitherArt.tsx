import { useEffect, useRef } from "react";
import { usePrefersDark } from "@/hooks/use-prefers-dark";
import { cn } from "@/lib/utils";
import { ditherField, paint, paletteColors } from "./dither";
import { BRAND_RAMPS, hexToRgb } from "./palette";
import type { Scene } from "./scenes";

/** Dithered art moves in steps, like the pixels it's made of. */
const FRAME_MS = 1000 / 12;

interface DitherArtProps {
  scene: Scene;
  /** Dither cells per side. */
  cells?: number;
  /** CSS pixels per cell. */
  scale?: number;
  /** Play the scene's slow loop. It always rests on its first frame when motion is reduced. */
  animate?: boolean;
  /** What the art shows, for assistive tech. Without one it's decorative. */
  label?: string;
  className?: string;
}

/** A brand scene dithered to a pixel canvas in the theme's ramp, scaled up crisp. */
export function DitherArt({ scene, cells = 64, scale = 2, animate = true, label, className }: DitherArtProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const dark = usePrefersDark();

  useEffect(() => {
    const context = canvasRef.current?.getContext("2d");
    if (!context) return;
    const ramp = BRAND_RAMPS[dark ? "dark" : "light"];
    const colors = paletteColors(ramp.ink.map(hexToRgb), hexToRgb(ramp.accent));
    const image = context.createImageData(cells, cells);
    const draw = (time: number) => {
      paint(ditherField(scene(time), { width: cells, height: cells, levels: ramp.ink.length }), colors, image.data);
      context.putImageData(image, 0, 0);
    };

    draw(0);
    if (!animate || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    let start: number | undefined;
    let last = 0;
    let frame = requestAnimationFrame(tick);
    function tick(now: number) {
      frame = requestAnimationFrame(tick);
      start ??= now;
      if (now - last < FRAME_MS) return;
      last = now;
      draw((now - start) / 1000);
    }
    return () => cancelAnimationFrame(frame);
  }, [scene, cells, animate, dark]);

  return (
    <canvas
      ref={canvasRef}
      width={cells}
      height={cells}
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      className={cn("shrink-0 [image-rendering:pixelated]", className)}
      style={{ width: cells * scale, height: cells * scale }}
    />
  );
}
