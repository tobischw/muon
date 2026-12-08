import { useEffect } from "react";
import { toast } from "sonner";
import type { FrameContext } from "@/lib/extension-host-api";
import { isMainWindow } from "@/features/popout/window-mode";
import { usePreferences } from "@/features/preferences/store";
import { useExtensions } from "../store";
import { ExtensionFrame } from "./ExtensionFrame";
import { followHostEvents } from "./frames";
import { HostDialogs } from "./HostDialogs";
import { useExtensionHost } from "./store";

const MAIN_CONTEXT: FrameContext = { surface: "main" };

/**
 * The extension host's root: forwards app events to frames, runs each active extension's hidden
 * background page (`main`): at startup, or once a command needs a lazy one, and shows the dialogs
 * extensions ask for. Mount once per window; background pages run in the main window only.
 */
export function ExtensionHost() {
  const mains = useExtensions((s) => s.contributions?.mains);
  const started = useExtensionHost((s) => s.startedMains);

  useEffect(() => {
    void usePreferences.getState().load();
    let stop: (() => void) | undefined;
    let cancelled = false;
    void followHostEvents().then((unlisten) => {
      if (cancelled) unlisten();
      else stop = unlisten;
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  }, []);

  // Once per app: a second `main` page would clear the hooks the first registered.
  const running = isMainWindow() ? (mains ?? []).filter((m) => m.activation === "startup" || started[m.extensionId]) : [];
  return (
    <>
      {/* Off screen rather than display:none, so the pages run like visible ones. */}
      <div aria-hidden className="pointer-events-none fixed -top-px -left-px size-px overflow-hidden opacity-0">
        {running.map((main) => (
          <ExtensionFrame
            key={main.extensionId}
            extensionId={main.extensionId}
            entry={main.entry}
            context={MAIN_CONTEXT}
            onFailure={(message) => toast.error(`${main.extensionId} couldn't start`, { id: `main:${main.extensionId}`, description: message })}
          />
        ))}
      </div>
      <HostDialogs />
    </>
  );
}
