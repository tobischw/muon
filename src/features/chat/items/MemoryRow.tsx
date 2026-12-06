import { useState } from "react";
import { Bookmark } from "lucide-react";
import type { ProjectId } from "@/lib/protocol";
import { changeMemory } from "@/features/project/actions";
import { changeLine, undoOf, type MemoryChange } from "@/features/project/memory";

interface MemoryRowProps {
  projectId: ProjectId;
  change: MemoryChange;
}

/** A quiet line for an entry the agent remembered, updated or forgot, with Undo. */
export function MemoryRow({ projectId, change }: MemoryRowProps) {
  const [undone, setUndone] = useState(false);
  const { label, entry } = changeLine(change);
  const undo = undoOf(change);
  const onUndo = async () => {
    if (undo && (await changeMemory(projectId, undo))) setUndone(true);
  };
  return (
    <div className="flex items-start gap-2.5 text-sm text-muted-foreground">
      <Bookmark aria-hidden className="mt-0.5 size-4 shrink-0" />
      <p className="min-w-0">
        {label}: <span className="selectable text-foreground/80">{entry}</span>
        {undo &&
          (undone ? (
            <span> · Undone</span>
          ) : (
            <>
              {" · "}
              <button type="button" onClick={() => void onUndo()} className="text-foreground underline-offset-2 hover:underline">
                Undo
              </button>
            </>
          ))}
      </p>
    </div>
  );
}
