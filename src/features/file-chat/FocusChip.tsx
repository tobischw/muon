import { FileText, X } from "lucide-react";
import { useFocusDrafts } from "./store";

/** The file a composer's next message is about, with a way to drop it. */
export function FocusChip({ composerKey }: { composerKey: string }) {
  const path = useFocusDrafts((s) => s.files[composerKey] ?? null);
  const clear = useFocusDrafts((s) => s.set);
  if (!path) return null;
  const slash = path.lastIndexOf("/");

  return (
    <div className="flex px-3 pt-3">
      <div className="flex h-8 max-w-full items-center gap-2 rounded-md border bg-muted/40 pr-1 pl-2.5 text-sm" title={path}>
        <FileText className="size-3.5 shrink-0 text-muted-foreground" />
        <span className="shrink-0 font-mono text-[12.5px]">{path.slice(slash + 1)}</span>
        {slash > 0 && <span className="min-w-0 truncate font-mono text-[11px] text-muted-foreground">{path.slice(0, slash)}</span>}
        <button
          type="button"
          aria-label={`Not about ${path}`}
          onClick={() => clear(composerKey, null)}
          className="grid size-6 shrink-0 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <X className="size-3" />
        </button>
      </div>
    </div>
  );
}
