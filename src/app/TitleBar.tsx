import { Puzzle, Search, Settings } from "lucide-react";
import type { ReactNode } from "react";
import { StatusItems } from "@/features/extensions/host";
import { SharingHere } from "@/features/multiplayer/Here";
import { openExtensions } from "@/features/extensions/view";
import { openPreferences } from "@/features/preferences";
import { UpdateButton } from "@/features/updates/UpdateButton";
import { titleBarHasPageButtons } from "@/features/workspace/sidebar/page-buttons";
import { useActivityBarOn } from "@/features/workspace/sidebar/setting";
import { useTabs } from "@/features/workspace/tabs-store";
import { TopTabs } from "@/features/workspace/TopTabs";
import { useUi } from "@/store/ui";

/**
 * Window chrome: top-level tabs in the drag region, search, extensions and settings. Extensions
 * and Settings live at the foot of the activity bar instead where it's on screen.
 */
export function TitleBar() {
  const setPaletteOpen = useUi((s) => s.setPaletteOpen);
  const activityBar = useActivityBarOn();
  const pageButtons = useTabs((s) => titleBarHasPageButtons(activityBar, s.tabs.find((t) => t.id === s.activeTabId)));

  return (
    // Left padding clears the macOS traffic lights of the overlay title bar (they end about 70px
    // in), with room to breathe before the first tab.
    <header data-tauri-drag-region className="flex h-11 shrink-0 items-center gap-3 border-b pr-2 pl-24">
      <TopTabs />
      <div data-tauri-drag-region className="h-full min-w-6 flex-1" />
      <StatusItems />
      <SharingHere />
      <UpdateButton />
      <button
        type="button"
        onClick={() => setPaletteOpen(true)}
        className="flex h-7 w-56 shrink-0 items-center gap-2 rounded-md border px-2.5 text-sm text-muted-foreground hover:border-ring"
      >
        <Search className="size-3.5" />
        Search
        <kbd className="ml-auto font-mono text-[11px]">⌘K</kbd>
      </button>
      {pageButtons && (
        <>
          <IconButton label="Extensions" onClick={() => openExtensions()}>
            <Puzzle className="size-4" />
          </IconButton>
          <IconButton label="Settings" onClick={openPreferences}>
            <Settings className="size-4" />
          </IconButton>
        </>
      )}
    </header>
  );
}

function IconButton({ label, onClick, children }: { label: string; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
    >
      {children}
    </button>
  );
}
