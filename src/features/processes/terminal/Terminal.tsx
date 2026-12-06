// xterm.js, loaded on demand (see TerminalView): a real terminal emulator, so progress bars,
// spinners, colors and full-screen programs render as they would in any terminal. Given `onInput`,
// it's also the keyboard: keys go to the program, and the program's terminal (a pty in the engine)
// does the rest, history, line editing and ^C included.
import "@xterm/xterm/css/xterm.css";
// Real bold and italic faces; without them the browser smears or slants the regular one.
import "@fontsource/geist-mono/700.css";
import "@fontsource/geist-mono/400-italic.css";
import "@fontsource/geist-mono/700-italic.css";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Terminal as XTerm } from "@xterm/xterm";
import { useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import { openLink } from "@/features/browser/open";
import { FONT_SIZE as CODE_FONT_SIZE } from "@/features/inspector/monaco/options";
import { UI_SETTINGS, useSetting } from "@/features/preferences/store";
import { terminalKey } from "./keys";
import { monospaceFont, terminalTheme } from "./theme";

const SCROLLBACK = 50_000;

/** What a parent can do with a mounted terminal. */
export interface TerminalHandle {
  write(text: string): void;
  /** Clears everything, scrollback included. */
  reset(): void;
  focus(): void;
  /** Selects the next (or previous) match; false when there's none. */
  find(query: string, direction: "next" | "previous"): boolean;
  clearSearch(): void;
  /** The whole buffer as plain text. */
  text(): string;
}

export interface TerminalSize {
  cols: number;
  rows: number;
}

export interface TerminalProps {
  /** Null until xterm has opened, and again once it's gone. */
  ref?: Ref<TerminalHandle | null>;
  /** Keys typed while it's focused, as a terminal sends them. Without it, it's output only. */
  onInput?: (data: string) => void;
  /** Its size in cells: once it has opened, then whenever it changes. */
  onResize?: (size: TerminalSize) => void;
  /** Treat a bare line feed as a new line, for output from a pipe rather than a terminal. */
  convertEol?: boolean;
}

export default function Terminal({ ref, onInput, onResize, convertEol = false }: TerminalProps) {
  const container = useRef<HTMLDivElement>(null);
  const [term, setTerm] = useState<{ xterm: XTerm; search: SearchAddon; fit: FitAddon } | null>(null);
  const fontSize = useSetting<number>(UI_SETTINGS.codeFontSize, CODE_FONT_SIZE);
  const interactive = onInput !== undefined;
  // xterm's listeners are set up once; they call whatever the latest props are.
  const latest = useRef({ onInput, onResize });
  useLayoutEffect(() => {
    latest.current = { onInput, onResize };
  });

  useEffect(() => {
    const element = container.current;
    if (!element) return;
    let disposed = false;
    const xterm = new XTerm({
      convertEol,
      cursorBlink: false,
      cursorInactiveStyle: "outline",
      fontFamily: monospaceFont(),
      fontSize,
      fontWeightBold: 700,
      scrollback: SCROLLBACK,
      // ⌥ types the characters macOS gives it (|, {, …), as in Terminal.app by default.
      macOptionIsMeta: false,
    });
    const fit = new FitAddon();
    const search = new SearchAddon();
    xterm.loadAddon(fit);
    xterm.loadAddon(search);
    // A click follows the link like any link in Muon; ⌘-click opens it in the system browser.
    xterm.loadAddon(new WebLinksAddon((event, uri) => openLink(uri, { metaKey: event.metaKey })));
    xterm.attachCustomKeyEventHandler((event) => {
      const action = terminalKey(event, xterm.hasSelection());
      if (event.type !== "keydown") return action === "terminal";
      switch (action) {
        case "terminal":
          return true;
        case "copy":
          event.preventDefault();
          void navigator.clipboard.writeText(xterm.getSelection());
          return false;
        case "selectAll":
          event.preventDefault();
          xterm.selectAll();
          return false;
        default:
          return false;
      }
    });
    const typed = xterm.onData((data) => latest.current.onInput?.(data));
    const resized = xterm.onResize(({ cols, rows }) => latest.current.onResize?.({ cols, rows }));
    const refit = () => requestAnimationFrame(() => !disposed && element.clientWidth > 0 && fit.fit());
    const resize = new ResizeObserver(refit);
    // Themes set tokens on <html>'s style, and the appearance setting toggles its `dark` class.
    const appearance = new MutationObserver(() => (xterm.options.theme = terminalTheme(latest.current.onInput !== undefined)));
    // Cell size is measured when opened, so the faces must be ready first.
    const faces = ["", "bold ", "italic ", "italic bold "].map((style) => document.fonts.load(`${style}${fontSize}px "Geist Mono"`));
    void Promise.allSettled(faces).then(() => {
      if (disposed) return;
      xterm.options.theme = terminalTheme(latest.current.onInput !== undefined);
      xterm.open(element);
      fit.fit();
      latest.current.onResize?.({ cols: xterm.cols, rows: xterm.rows });
      resize.observe(element);
      appearance.observe(document.documentElement, { attributes: true, attributeFilter: ["class", "style"] });
      setTerm({ xterm, search, fit });
    });
    return () => {
      disposed = true;
      typed.dispose();
      resized.dispose();
      resize.disconnect();
      appearance.disconnect();
      xterm.dispose();
      setTerm(null);
    };
    // Built once; options that change later are applied by the effects below.
  }, []);

  useEffect(() => {
    if (!term) return;
    term.xterm.options.disableStdin = !interactive;
    term.xterm.options.theme = terminalTheme(interactive);
  }, [term, interactive]);

  useEffect(() => {
    if (term) term.xterm.options.convertEol = convertEol;
  }, [term, convertEol]);

  useEffect(() => {
    if (!term || term.xterm.options.fontSize === fontSize) return;
    term.xterm.options.fontSize = fontSize;
    term.fit.fit();
  }, [term, fontSize]);

  useImperativeHandle<TerminalHandle | null, TerminalHandle | null>(
    ref,
    () =>
      term && {
        write: (text) => term.xterm.write(text),
        reset: () => term.xterm.reset(),
        focus: () => term.xterm.focus(),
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

  return <div ref={container} data-terminal={interactive ? "" : undefined} className="h-full w-full overflow-hidden px-2 py-1" />;
}

function bufferText(xterm: XTerm): string {
  const buffer = xterm.buffer.active;
  const lines: string[] = [];
  for (let i = 0; i < buffer.length; i++) lines.push(buffer.getLine(i)?.translateToString(true) ?? "");
  return lines.join("\n").trimEnd();
}
