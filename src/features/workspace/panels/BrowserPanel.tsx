import { useRef } from "react";
import { BrowserBar } from "@/features/browser/BrowserBar";
import { Favicon } from "@/features/browser/Favicon";
import { useBrowserPanel } from "@/features/browser/use-browser-panel";
import type { PanelProps } from "./types";

/**
 * A web page. The bar is the app's; the page itself is a native webview laid over the viewport
 * (features/browser/views), which shows through only while the page is hidden under a menu or a
 * drag: then the viewport shows the page's icon and title in its place.
 */
export function BrowserPanel({ api, containerApi, params }: PanelProps<"browser">) {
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
