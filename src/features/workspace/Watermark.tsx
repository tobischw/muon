import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { openNewThread, openPanel } from "./open";
import { usePanelEntries } from "./panel-entries";
import { PanelEntryIcon } from "./PanelEntryIcon";

/** Shown when every panel is closed: a new thread, or any standalone or extension panel back. */
export function Watermark() {
  const entries = usePanelEntries();
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 px-4 text-sm text-muted-foreground">
      <p>Nothing open</p>
      <Button size="sm" onClick={openNewThread}>
        <Plus className="size-3.5" />
        New thread
      </Button>
      <div className="flex max-w-sm flex-wrap justify-center gap-2">
        {entries.map((entry) => (
          <Button key={entry.key} size="sm" variant="outline" onClick={() => openPanel(entry.spec)}>
            <PanelEntryIcon entry={entry} className="size-3.5" />
            {entry.title}
            {entry.detail && <span className="text-muted-foreground">{entry.detail}</span>}
          </Button>
        ))}
      </div>
    </div>
  );
}
