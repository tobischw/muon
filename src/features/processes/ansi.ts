// Plain text from terminal output, for one-line previews and port links outside the terminal view.

// CSI (colors, cursor moves), OSC (titles, links; ended by BEL or ST) and two-byte escapes.
const ESCAPES = /\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]/g;

export function stripAnsi(text: string): string {
  return text.replace(ESCAPES, "");
}

/**
 * The last line with something visible on it, as a terminal would leave it: a carriage return
 * (progress bars, spinners) overwrites the line, so only what follows the last one counts.
 * Null when there's no visible text.
 */
export function lastVisibleLine(text: string): string | null {
  const lines = stripAnsi(text).split("\n");
  for (let i = lines.length - 1; i >= 0; i--) {
    const shown = lines[i].split("\r").filter((part) => part.trim() !== "").at(-1)?.trim();
    if (shown) return shown;
  }
  return null;
}
