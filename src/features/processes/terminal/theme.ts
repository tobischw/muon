// The terminal's colors, taken from the app's CSS tokens so it follows light and dark mode.
// Tokens are oklch; xterm wants plain colors, so each is resolved through a 1px canvas.
import type { ITheme } from "@xterm/xterm";

let canvas: CanvasRenderingContext2D | null = null;

function rgba(css: string, alpha = 1): string {
  canvas ??= document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  if (!canvas) return css;
  canvas.clearRect(0, 0, 1, 1);
  canvas.fillStyle = css;
  canvas.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = canvas.getImageData(0, 0, 1, 1).data;
  return `rgba(${r}, ${g}, ${b}, ${((a / 255) * alpha).toFixed(3)})`;
}

/** The app's monospace font stack (`--font-mono`), for the terminal's cells. */
export function monospaceFont(): string {
  return getComputedStyle(document.documentElement).getPropertyValue("--font-mono").trim() || "ui-monospace, monospace";
}

/** Colors for the current appearance; the cursor shows only where there's something to type into. */
export function terminalTheme(interactive: boolean): ITheme {
  const style = getComputedStyle(document.documentElement);
  const token = (name: string, alpha?: number) => rgba(style.getPropertyValue(`--${name}`).trim(), alpha);
  const background = token("background");
  const muted = token("muted-foreground");
  // ANSI black and white map to gray and the text color, so both stay legible on either background.
  const ansi = {
    black: muted,
    red: token("status-failed"),
    green: token("status-done"),
    yellow: token("status-waiting"),
    blue: token("status-working"),
    magenta: token("agent-1"),
    cyan: token("agent-5"),
    white: token("foreground"),
  };
  return {
    background,
    foreground: token("foreground"),
    cursor: interactive ? token("foreground") : background,
    cursorAccent: background,
    selectionBackground: token("muted-foreground", 0.3),
    ...ansi,
    brightBlack: ansi.black,
    brightRed: ansi.red,
    brightGreen: ansi.green,
    brightYellow: ansi.yellow,
    brightBlue: ansi.blue,
    brightMagenta: ansi.magenta,
    brightCyan: ansi.cyan,
    brightWhite: ansi.white,
  };
}
