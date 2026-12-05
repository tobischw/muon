import { lazy, Suspense } from "react";
import type { TerminalProps } from "./Terminal";

// xterm.js is a few hundred KB: loaded the first time a terminal is shown, not at startup.
const Terminal = lazy(() => import("./Terminal"));

/**
 * A terminal (xterm.js) that fills its container, kept free of process specifics so a future
 * interactive shell panel can reuse it. Its handle arrives through `ref` once xterm has opened.
 */
export function TerminalView(props: TerminalProps) {
  return (
    <Suspense fallback={null}>
      <Terminal {...props} />
    </Suspense>
  );
}
