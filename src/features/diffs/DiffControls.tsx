import { ChevronDown, ChevronUp, Columns2, Rows2 } from "lucide-react";
import type { RefObject } from "react";
import { Button } from "@/components/ui/button";
import type { DiffNavigator } from "@/features/inspector/monaco/DiffView";

interface DiffControlsProps {
  /** Omit to leave out the previous/next buttons. */
  navigator?: RefObject<DiffNavigator | null>;
  sideBySide: boolean;
  onToggleLayout: () => void;
}

/** Previous and next change, and side by side or inline: the buttons at the end of a diff's header. */
export function DiffControls({ navigator, sideBySide, onToggleLayout }: DiffControlsProps) {
  return (
    <span className="flex items-center">
      {navigator && (
        <>
          <IconButton label="Previous change (⇧F7)" onClick={() => navigator.current?.previous()}>
            <ChevronUp className="size-4" />
          </IconButton>
          <IconButton label="Next change (F7)" onClick={() => navigator.current?.next()}>
            <ChevronDown className="size-4" />
          </IconButton>
        </>
      )}
      <IconButton label={sideBySide ? "Inline" : "Side by side"} onClick={onToggleLayout}>
        {sideBySide ? <Rows2 className="size-4" /> : <Columns2 className="size-4" />}
      </IconButton>
    </span>
  );
}

function IconButton({ label, onClick, children }: { label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <Button size="icon" variant="ghost" className="size-8" aria-label={label} title={label} onClick={onClick}>
      {children}
    </Button>
  );
}
