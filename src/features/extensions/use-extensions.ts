import { useEffect } from "react";
import { useApplyThemes } from "./contributions/color-theme";
import { followExtensions } from "./store";

/** Loads extensions, follows the engine's news about them, and applies the themes. Mount once at the app root. */
export function useExtensionsRuntime(): void {
  useApplyThemes();

  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    void followExtensions().then((unlisten) => {
      if (cancelled) unlisten();
      else stop = unlisten;
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  }, []);
}
