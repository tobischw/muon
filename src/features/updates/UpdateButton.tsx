import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Markdown } from "@/features/chat/items/Markdown";
import { useAgents } from "@/store/agents-store";
import { restartWarning, shortNotes, showsIndicator, statusLine, workingThreadCount } from "./model";
import { restartToUpdate, useUpdates } from "./store";

/** The title bar's "Update": shown once an update is found, with its notes and the restart. */
export function UpdateButton() {
  const state = useUpdates();
  const working = useAgents(workingThreadCount);
  const [open, setOpen] = useState(false);
  if (!showsIndicator(state) || !state.update) return null;

  const { version, currentVersion, notes } = state.update;
  const ready = state.phase === "ready";
  const warning = ready ? restartWarning(working) : null;

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button type="button" className="flex h-7 shrink-0 items-center gap-1.5 rounded-md border px-2.5 text-sm hover:border-ring">
          {ready && <span aria-hidden className="size-1.5 rounded-full bg-foreground" />}
          Update
        </button>
      </PopoverTrigger>
      <PopoverContent align="end" className="flex w-80 flex-col gap-3">
        <div>
          <p className="font-medium">Muon {version}</p>
          <p className="text-sm text-muted-foreground">You have {currentVersion}</p>
        </div>
        {notes.trim() && (
          <div className="max-h-56 overflow-y-auto text-sm">
            <Markdown text={shortNotes(notes)} />
          </div>
        )}
        {!ready && <p className="text-sm text-muted-foreground">{statusLine(state)}</p>}
        {warning && <p className="text-sm">{warning}</p>}
        <div className="flex justify-end gap-2">
          <Button variant="ghost" size="sm" onClick={() => setOpen(false)}>
            Later
          </Button>
          <Button size="sm" disabled={!ready} onClick={() => void restartToUpdate()}>
            {warning ? "Restart anyway" : "Restart to update"}
          </Button>
        </div>
      </PopoverContent>
    </Popover>
  );
}
