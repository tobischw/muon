import { SquareArrowDownLeft } from "lucide-react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { MOVE_BACK, moveBackToMain, popoutTitleMenu, usePopoutTitle } from "./popout-window";

/**
 * A pop-out window's chrome: the traffic lights, its panel's title, and the way back to the main
 * window, also in its right-click menu. The side columns clear the traffic lights either way, so
 * the title stays centered.
 */
export function PopoutTitleBar() {
  const title = usePopoutTitle();
  return (
    <ContextMenuFor items={popoutTitleMenu}>
      <header data-tauri-drag-region className="grid h-11 shrink-0 grid-cols-[5.5rem_minmax(0,1fr)_5.5rem] items-center border-b px-2">
        <span data-tauri-drag-region className="h-full" />
        <h1 data-tauri-drag-region className="truncate text-center text-sm font-medium">
          {title}
        </h1>
        <button
          type="button"
          aria-label={MOVE_BACK}
          title={MOVE_BACK}
          onClick={moveBackToMain}
          className="grid size-7 place-items-center justify-self-end rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <SquareArrowDownLeft className="size-4" />
        </button>
      </header>
    </ContextMenuFor>
  );
}
