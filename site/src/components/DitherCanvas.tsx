import { useEffect, useRef } from "react";
import { ditherField, paint, paletteColors } from "@brand/dither.ts";
import { BRAND_RAMPS, hexToRgb } from "@brand/palette.ts";
import type { Scene } from "@brand/scenes.ts";
import { useDark } from "@site/use-dark";

/** Dithered art moves in steps, like the pixels it's made of. Same rate as the app. */
const FRAME_MS = 1000 / 12;

interface DitherCanvasProps {
  scene: Scene;
  /** Dither cells across. */
  width?: number;
  /** Dither cells down; defaults to square. */
  height?: number;
  /** CSS pixels per cell. Ignored when `fluid` is set. */
  scale?: number;
  /** Stretch to the container's width, keeping the aspect ratio. */
  fluid?: boolean;
  /** Show only the resting frame. */
  still?: boolean;
  /** What the art shows, for assistive tech. Without one it's decorative. */
  label?: string;
  className?: string;
}

/**
 * A brand scene dithered in the theme's ramp, like the app's DitherArt but any shape and
 * paused while off screen. It rests on its first frame when motion is reduced.
 */
export function DitherCanvas({ scene, width = 64, height = width, scale = 2, fluid, still, label, className }: DitherCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const dark = useDark();

  useEffect(() => {
    const canvas = canvasRef.current;
    const context = canvas?.getContext("2d");
    if (!canvas || !context) return;
    const ramp = BRAND_RAMPS[dark ? "dark" : "light"];
    const colors = paletteColors(ramp.ink.map(hexToRgb), hexToRgb(ramp.accent));
    const image = context.createImageData(width, height);
    const draw = (time: number) => {
      paint(ditherField(scene(time), { width, height, levels: ramp.ink.length }), colors, image.data);
      context.putImageData(image, 0, 0);
    };

    draw(0);
    if (still || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;

    let visible = false;
    const observer = new IntersectionObserver(([entry]) => (visible = entry.isIntersecting));
    observer.observe(canvas);
    let elapsed = 0;
    let last: number | undefined;
    let frame = requestAnimationFrame(tick);
    function tick(now: number) {
      frame = requestAnimationFrame(tick);
      // Time only runs while the art is on screen, so it picks up where it left off.
      if (!visible) {
        last = undefined;
        return;
      }
      last ??= now;
      if (now - last < FRAME_MS) return;
      elapsed += now - last;
      last = now;
      draw(elapsed / 1000);
    }
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [scene, width, height, still, dark]);

  return (
    <canvas
      ref={canvasRef}
      width={width}
      height={height}
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      className={`shrink-0 [image-rendering:pixelated] ${className ?? ""}`}
      style={fluid ? { width: "100%", aspectRatio: `${width} / ${height}` } : { width: width * scale, height: height * scale }}
    />
  );
}
