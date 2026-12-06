import { ArrowLeft, ArrowRight, ExternalLink, RotateCw, X } from "lucide-react";
import { useState, type ReactNode, type Ref } from "react";
import type { BrowserCommand } from "@/lib/api";
import { cn } from "@/lib/utils";
import { addressOf, addressToUrl } from "./address";
import type { PageState } from "./pages";

interface BrowserBarProps {
  page: PageState;
  /** The address to show when the page hasn't reported one yet. */
  fallbackUrl: string | null;
  addressRef: Ref<HTMLInputElement>;
  onNavigate: (url: string) => void;
  onCommand: (command: BrowserCommand) => void;
  onOpenExternal: () => void;
}

/** Back, forward, reload or stop, the address, and "open in your browser". */
export function BrowserBar({ page, fallbackUrl, addressRef, onNavigate, onCommand, onOpenExternal }: BrowserBarProps) {
  // What's typed while the field has focus; otherwise the field shows the page's address.
  const [draft, setDraft] = useState<string | null>(null);
  const shown = addressOf(page.url ?? fallbackUrl);
  const hasPage = page.url !== null || fallbackUrl !== null;

  return (
    <div className="relative flex h-10 shrink-0 items-center gap-0.5 border-b px-1.5">
      <BarButton label="Back" keys="⌘[" disabled={!hasPage || page.canGoBack === false} onClick={() => onCommand("back")}>
        <ArrowLeft />
      </BarButton>
      <BarButton label="Forward" keys="⌘]" disabled={!hasPage || page.canGoForward === false} onClick={() => onCommand("forward")}>
        <ArrowRight />
      </BarButton>
      {page.loading ? (
        <BarButton label="Stop" onClick={() => onCommand("stop")}>
          <X />
        </BarButton>
      ) : (
        <BarButton label="Reload" keys="⌘R" disabled={!hasPage} onClick={() => onCommand("reload")}>
          <RotateCw />
        </BarButton>
      )}
      <input
        ref={addressRef}
        value={draft ?? shown}
        placeholder="Search or enter address"
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        aria-label="Address"
        onFocus={(e) => {
          setDraft(shown);
          e.currentTarget.select();
        }}
        onBlur={() => setDraft(null)}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            const url = addressToUrl(e.currentTarget.value);
            if (url) onNavigate(url);
            e.currentTarget.blur();
          } else if (e.key === "Escape") {
            e.currentTarget.blur();
          }
        }}
        className={cn(
          "mx-1 h-7 min-w-0 flex-1 rounded-md bg-transparent px-2 text-[13px] outline-none placeholder:text-muted-foreground/70",
          "hover:bg-accent/60 focus:bg-accent",
          draft === null && "text-muted-foreground",
        )}
      />
      <BarButton label="Open in your browser" disabled={!page.url && !fallbackUrl} onClick={onOpenExternal}>
        <ExternalLink />
      </BarButton>
      {page.loading && <span aria-hidden className="activity-bar pointer-events-none absolute inset-x-0 -bottom-px h-px" />}
    </div>
  );
}

function BarButton({ label, keys, disabled, onClick, children }: { label: string; keys?: string; disabled?: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={keys ? `${label} (${keys})` : label}
      disabled={disabled}
      onClick={onClick}
      className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground disabled:pointer-events-none disabled:opacity-35 [&_svg]:size-4"
    >
      {children}
    </button>
  );
}
