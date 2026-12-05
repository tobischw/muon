import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { HOST_LIMITS, type FrameContext } from "@/lib/extension-host-api";
import { cn } from "@/lib/utils";
import { createHostHandler } from "./backend";
import { FrameBridge } from "./bridge";
import { addFrame, clearCodeHooks } from "./frames";
import { useFrameIdentity } from "./identity";
import { readTheme } from "./theme";

interface ExtensionFrameProps {
  extensionId: string;
  /** The page's `muon-ext:` URL. */
  entry: string;
  context: FrameContext;
  /** Panels: the frame set its tab title. */
  onTitle?: (title: string) => void;
  /** Background pages report failures here instead of showing them. */
  onFailure?: (message: string) => void;
  className?: string;
}

type FrameState = { status: "loading" } | { status: "ready" } | { status: "failed"; message: string };

/** At most this many automatic restarts within the window before the frame is stopped. */
const MAX_RESTARTS = 3;
const RESTART_WINDOW_MS = 10_000;

/**
 * An extension page in a sandboxed iframe: scripts only, an opaque origin, no access to the app,
 * its storage or Tauri. It talks to Muon only through the bridge, which checks every call. A page
 * that fails to start, or navigates away, is stopped and shows a Reload button.
 */
export function ExtensionFrame({ extensionId, entry, context, onTitle, onFailure, className }: ExtensionFrameProps) {
  const { identity, reloadKey } = useFrameIdentity(extensionId, context.surface);
  const [attempt, setAttempt] = useState(0);
  // Automatic restarts after the iframe reloaded on its own (it was moved in the page, or the
  // page navigated): a few are expected, a loop is not.
  const restarts = useRef<number[]>([]);
  const [state, setState] = useState<FrameState>({ status: "loading" });
  const iframeRef = useRef<HTMLIFrameElement>(null);
  const bridgeRef = useRef<FrameBridge | null>(null);
  const onLoadRef = useRef<() => void>(() => {});
  // The latest values, for callbacks that outlive a render.
  const latest = useRef({ context, onTitle, onFailure });
  latest.current = { context, onTitle, onFailure };

  useEffect(() => {
    const iframe = iframeRef.current;
    if (!identity || !iframe) return;
    setState({ status: "loading" });
    const bridge = new FrameBridge({
      identity,
      port: () => iframe.contentWindow,
      handle: (method, params) => handler(method, params),
    });
    const handler = createHostHandler({
      bridge: () => bridge,
      context: () => latest.current.context,
      setTitle: (title) => latest.current.onTitle?.(title),
    });
    bridgeRef.current = bridge;
    let removeFrame = () => {};
    let loads = 0;

    const fail = (message: string) => {
      bridge.dispose();
      removeFrame();
      setState({ status: "failed", message });
      latest.current.onFailure?.(message);
    };
    onLoadRef.current = async () => {
      // A second load: the iframe was moved (dragging the panel reloads it), or the page
      // navigated. Start it again from scratch; a page that isn't ours never answers `init`.
      if (++loads > 1) {
        const now = Date.now();
        restarts.current = [...restarts.current.filter((t) => now - t < RESTART_WINDOW_MS), now];
        if (restarts.current.length > MAX_RESTARTS) return fail("The page keeps reloading");
        setAttempt((n) => n + 1);
        return;
      }
      if (identity.surface === "main") await clearCodeHooks(extensionId).catch(() => {});
      try {
        await bridge.call(
          "init",
          { extension: { id: identity.extensionId, version: identity.version }, context: latest.current.context, theme: readTheme() },
          HOST_LIMITS.initTimeoutMs,
        );
        removeFrame = addFrame(bridge);
        setState({ status: "ready" });
      } catch (err) {
        fail(err instanceof Error ? err.message : String(err));
      }
    };
    const onMessage = (event: MessageEvent) => bridge.receive(event);
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
      bridge.dispose();
      removeFrame();
      bridgeRef.current = null;
    };
    // `identity` is read once per load; `reloadKey` says when it changed enough to reload.
  }, [extensionId, reloadKey, attempt, !!identity]);

  const contextJson = JSON.stringify(context);
  useEffect(() => {
    if (state.status === "ready") bridgeRef.current?.emit("context", JSON.parse(contextJson) as FrameContext);
  }, [contextJson, state.status]);

  if (!identity) return null;
  return (
    <div className={cn("relative size-full", className)}>
      <iframe
        key={`${reloadKey}:${attempt}`}
        ref={iframeRef}
        src={entry}
        title={extensionId}
        sandbox="allow-scripts"
        referrerPolicy="no-referrer"
        onLoad={() => onLoadRef.current()}
        className={cn("size-full border-0 bg-transparent", state.status !== "ready" && "invisible")}
      />
      {state.status === "failed" && (
        <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 p-6 text-center text-sm">
          <p className="font-medium">This panel failed to load</p>
          <p className="max-w-sm text-muted-foreground">{state.message}</p>
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              restarts.current = [];
              setAttempt((n) => n + 1);
            }}
          >
            Reload
          </Button>
        </div>
      )}
    </div>
  );
}
