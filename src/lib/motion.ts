// Entrances played from script, for elements in dock panels that should animate once.
// A CSS animation restarts whenever dockview re-attaches a hidden panel's DOM; these don't.
// They read the --motion-* tokens from index.css, so both kinds keep the same timing.
import type { SyntheticEvent } from "react";

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** How recently something must have started to animate in as it appears; older ones were already there. */
const FRESH_MS = 1500;

/** Items that arrive together enter one after another, this far apart, up to `STAGGER_MAX` steps. */
const STAGGER_MS = 45;
const STAGGER_MAX = 4;

/** A CSS time in ms. The minifier may rewrite `160ms` as `.16s`. */
function toMs(time: string): number {
  const value = parseFloat(time);
  return time.trim().endsWith("ms") ? value : value * 1000;
}

interface Entrance {
  /** Keyframes, given the root's computed style to read tokens from. */
  keyframes: (tokens: CSSStyleDeclaration) => Keyframe[];
  duration: string;
  easing: string;
  delay?: number;
}

function play(el: HTMLElement | null, { keyframes, duration, easing, delay = 0 }: Entrance): void {
  if (!el || typeof el.animate !== "function" || window.matchMedia(REDUCED_MOTION).matches) return;
  const tokens = getComputedStyle(document.documentElement);
  const ms = toMs(tokens.getPropertyValue(duration));
  if (!(ms > 0)) return;
  // "backwards" holds the first frame through a stagger delay, so the item never flashes in early.
  el.animate(keyframes(tokens), { duration: ms, delay, fill: "backwards", easing: tokens.getPropertyValue(easing).trim() });
}

/** Plays the standard entrance from a single starting frame; it eases to the element's own style. */
function enter(el: HTMLElement | null, from: (tokens: CSSStyleDeclaration) => Keyframe): void {
  play(el, { keyframes: (tokens) => [{ ...from(tokens), offset: 0 }], duration: "--motion-base", easing: "--motion-ease" });
}

/** Ref callback that fades the element in as it mounts, like `animate-fade-in`. */
export function fadeIn(el: HTMLElement | null): void {
  enter(el, () => ({ opacity: 0 }));
}

/** Ref callback that fades the element in, rising a few pixels, as it mounts, like `animate-fade-up`. */
export function fadeUp(el: HTMLElement | null): void {
  enter(el, (tokens) => ({ opacity: 0, transform: `translateY(${tokens.getPropertyValue("--motion-rise").trim()})` }));
}

/** How many arrivals have mounted in this frame; the next one waits behind them. */
let arrivalsThisFrame = 0;

function nextStaggerDelay(): number {
  if (arrivalsThisFrame === 0) requestAnimationFrame(() => (arrivalsThisFrame = 0));
  return Math.min(arrivalsThisFrame++, STAGGER_MAX) * STAGGER_MS;
}

/**
 * Ref callback for an item the agent adds to a transcript: it rises and comes into focus.
 * Several arriving at once (a burst of tool calls) follow each other instead of popping in together.
 */
export function arrive(el: HTMLElement | null): void {
  if (!el) return;
  play(el, {
    keyframes: () => [
      { opacity: 0, transform: "translateY(8px)", filter: "blur(2px)" },
      { opacity: 1, transform: "none", filter: "blur(0)" },
    ],
    duration: "--motion-arrive",
    easing: "--motion-arrive-ease",
    delay: nextStaggerDelay(),
  });
}

/**
 * Ref callback for a message the user just sent: it rises from the composer below, growing from
 * its bottom-right corner, and lands with a slight overshoot. Opacity is full well before it lands.
 */
export function sendIn(el: HTMLElement | null): void {
  play(el, {
    keyframes: () => [
      { opacity: 0, transform: "translateY(20px) scale(0.94)", transformOrigin: "100% 100%" },
      { opacity: 1, offset: 0.35 },
      { opacity: 1, transform: "none", transformOrigin: "100% 100%" },
    ],
    duration: "--motion-send",
    easing: "--motion-send-ease",
  });
}

/** Whether something that started at `at` (epoch ms) is new enough to animate in. */
export function isFresh(at: number): boolean {
  return Date.now() - at < FRESH_MS;
}

/** onLoad for an `<img className="fade-on-load">`: fades it in once it's decoded. */
export function revealImage(e: SyntheticEvent<HTMLImageElement>): void {
  const img = e.currentTarget;
  void img
    .decode()
    .catch(() => undefined)
    .then(() => {
      img.dataset.loaded = "";
    });
}
