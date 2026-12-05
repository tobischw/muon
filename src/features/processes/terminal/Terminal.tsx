// xterm.js, loaded on demand (see TerminalView): a real terminal emulator, so progress bars,
// spinners and colors from dev servers and build tools render as they would in a terminal.
import "@xterm/xterm/css/xterm.css";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { Terminal as XTerm } from "@xterm/xterm";
import { useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import { terminalTheme } from "./theme";

const FONT_FAMILY = '"Geist Mono", ui-monospace, "SF Mono", Menlo, monospace';
const FONT_SIZE = 12;
const SCROLLBACK = 50_000;

/** What a parent can do with a mounted terminal. */
export interface TerminalHandle {
  write(text: string): void;
  /** Clears everything, scrollback included. */
  reset(): void;
  /** Selects the next (or previous) match; false when there's none. */
  find(query: string, direction: "next" | "previous"): boolean;
  clearSearch(): void;
  /** The whole buffer as plain text. */
  text(): string;
}

export interface TerminalProps {
  /** Null until xterm has opened, and again once it's gone. */
  ref?: Ref<TerminalHandle | null>;
}

/** Output only for now (no stdin); an interactive shell panel would add input and resize events here. */
export default function Terminal({ ref }: TerminalProps) {
  const container = useRef<HTMLDivElement>(null);
  const [term, setTerm] = useState<{ xterm: XTerm; search: SearchAddon } | null>(null);

  useEffect(() => {
    const element = container.current;
    if (!element) return;
    let disposed = false;
    const xterm = new XTerm({
      convertEol: true,
      disableStdin: true,
      cursorBlink: false,
      cursorInactiveStyle: "none",
      fontFamily: FONT_FAMILY,
      fontSize: FONT_SIZE,
      scrollback: SCROLLBACK,
      theme: terminalTheme(),
    });
    const fit = new FitAddon();
    const search = new SearchAddon();
    xterm.loadAddon(fit);
    xterm.loadAddon(search);
    const refit = () => requestAnimationFrame(() => !disposed && element.clientWidth > 0 && fit.fit());
    const resize = new ResizeObserver(refit);
    // The theme follows the `dark` class on <html>, which the appearance setting toggles.
    const appearance = new MutationObserver(() => (xterm.options.theme = terminalTheme()));
    // Cell size is measured when opened, so the font must be ready first.
    void document.fonts.load(`${FONT_SIZE}px "Geist Mono"`).finally(() => {
      if (disposed) return;
      xterm.open(element);
      refit();
      resize.observe(element);
      appearance.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
      setTerm({ xterm, search });
    });
    return () => {
      disposed = true;
      resize.disconnect();
      appearance.disconnect();
      xterm.dispose();
      setTerm(null);
    };
  }, []);

  useImperativeHandle<TerminalHandle | null, TerminalHandle | null>(
    ref,
    () =>
      term && {
        write: (text) => term.xterm.write(text),
        reset: () => term.xterm.reset(),
        find: (query, direction) =>
          direction === "next" ? term.search.findNext(query, { incremental: true }) : term.search.findPrevious(query),
        clearSearch: () => {
          term.search.clearDecorations();
          term.xterm.clearSelection();
        },
        text: () => bufferText(term.xterm),
      },
    [term],
  );

  return <div ref={container} className="h-full w-full overflow-hidden px-2 py-1" />;
}

function bufferText(xterm: XTerm): string {
  const buffer = xterm.buffer.active;
  const lines: string[] = [];
  for (let i = 0; i < buffer.length; i++) lines.push(buffer.getLine(i)?.translateToString(true) ?? "");
  return lines.join("\n").trimEnd();
}
