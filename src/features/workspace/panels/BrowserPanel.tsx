import { useRef } from "react";
import { Button } from "@/components/ui/button";
import { BrowserBar } from "@/features/browser/BrowserBar";
import { Favicon } from "@/features/browser/Favicon";
import { useBrowserPanel } from "@/features/browser/use-browser-panel";
import { askMainWindow } from "@/features/popout/requests";
import { isMainWindow } from "@/features/popout/window-mode";
import type { PanelProps } from "./types";

/**
 * A web page. The bar is the app's; the page itself is a native webview laid over the viewport
 * (features/browser/views), which shows through only while the page is hidden under a menu or a
 * drag: then the viewport shows the page's icon and title in its place. Pages are webviews of the
 * main window (src-tauri/src/browser), so a pop-out window offers to open it there instead.
 */
export function BrowserPanel(props: PanelProps<"browser">) {
  return isMainWindow() ? <BrowserPage {...props} /> : <InMainWindowOnly url={props.params.url} />;
}

function BrowserPage({ api, containerApi, params }: PanelProps<"browser">) {
  const panel = useRef<HTMLDivElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const address = useRef<HTMLInputElement>(null);
  const { page, navigate, run, openInSystem } = useBrowserPanel(api, containerApi, params, { panel, viewport, address });
  const url = page.url ?? params.url ?? null;

  return (
    <div ref={panel} className="flex h-full min-h-0 flex-col bg-background">
      <BrowserBar page={page} fallbackUrl={params.url ?? null} addressRef={address} onNavigate={navigate} onCommand={run} onOpenExternal={openInSystem} />
      <div ref={viewport} className="relative min-h-0 flex-1">
        <div className="absolute inset-0 grid place-items-center p-6 text-center text-sm text-muted-foreground">
          {page.error ? (
            <p className="max-w-80">{page.error}</p>
          ) : url ? (
            <div className="flex max-w-80 items-center gap-2 opacity-60">
              <Favicon src={page.favicon ?? params.icon} className="size-4 shrink-0" />
              <span className="truncate">{page.title ?? url}</span>
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}

function InMainWindowOnly({ url }: { url?: string }) {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 px-4 text-sm text-muted-foreground">
      <p>Web pages open in the main window.</p>
      <Button size="sm" variant="outline" onClick={() => askMainWindow({ type: "openBrowser", url })}>
        Open there
      </Button>
    </div>
  );
}
