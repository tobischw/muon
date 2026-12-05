import { useEffect, useState } from "react";
import { useDebounced } from "@/hooks/use-debounced";
import { usePrefersDark } from "@/hooks/use-prefers-dark";
import { errorMessage, renderMermaid } from "./render";

export type MermaidRender = { status: "loading" } | { status: "ready"; svg: string } | { status: "error"; error: string };

/** Quiet time before re-rendering changed source, e.g. while an agent is still writing it. */
const SETTLE_MS = 250;

/** `code` rendered to SVG, again whenever it settles or the theme changes. Keeps the last result meanwhile. */
export function useMermaid(code: string): MermaidRender {
  const settled = useDebounced(code, SETTLE_MS);
  const dark = usePrefersDark();
  const [state, setState] = useState<MermaidRender>({ status: "loading" });

  useEffect(() => {
    let current = true;
    renderMermaid(settled, dark).then(
      (svg) => current && setState({ status: "ready", svg }),
      (err: unknown) => current && setState({ status: "error", error: errorMessage(err) }),
    );
    return () => {
      current = false;
    };
  }, [settled, dark]);

  return state;
}
