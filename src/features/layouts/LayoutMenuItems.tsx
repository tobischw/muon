import { LayoutPanelLeft, Undo2 } from "lucide-react";
import { DropdownMenuItem, DropdownMenuSeparator } from "@/components/ui/dropdown-menu";
import { useUi } from "@/store/ui";
import { applyOffer, canUndoLayout, passOnOffer, undoLayout } from "./actions";
import { LayoutGlyph } from "./LayoutGlyph";
import type { LayoutOffer } from "./offer";

/** The offer at the top of the panels menu: what it is, what it changes, Apply and Not now. */
export function LayoutOfferItems({ tabId, offer }: { tabId: string; offer: LayoutOffer }) {
  return (
    <>
      <div className="flex flex-col gap-1 px-2 pt-1.5 pb-1" title={offer.reason ?? undefined}>
        <span className="flex items-center gap-2 text-sm font-medium">
          <LayoutGlyph spec={offer.spec} className="text-foreground" />
          {offer.title}
        </span>
        <span className="text-xs text-muted-foreground">{offer.description}</span>
      </div>
      <div className="flex gap-1 px-1 pb-1">
        <DropdownMenuItem className="flex-1 justify-center border border-border" onSelect={() => applyOffer(tabId, offer)}>
          Apply
        </DropdownMenuItem>
        <DropdownMenuItem className="flex-1 justify-center text-muted-foreground" onSelect={() => passOnOffer(tabId, offer)}>
          Not now
        </DropdownMenuItem>
      </div>
      <DropdownMenuSeparator />
    </>
  );
}

/** The foot of the panels menu: pick any profile, or take the last one back. */
export function LayoutMenuFooter({ tabId }: { tabId: string }) {
  const openPalette = useUi((s) => s.openPalette);
  // The menu's content mounts on open, so this is read as the menu opens.
  const undoable = canUndoLayout(tabId);
  return (
    <>
      <DropdownMenuSeparator />
      <DropdownMenuItem onSelect={() => openPalette("layouts")}>
        <LayoutPanelLeft />
        Layout profiles…
      </DropdownMenuItem>
      {undoable && (
        <DropdownMenuItem onSelect={() => undoLayout(tabId)}>
          <Undo2 />
          Undo layout
        </DropdownMenuItem>
      )}
    </>
  );
}
