import { ChevronRight } from "lucide-react";
import { useState } from "react";
import { formatBytes } from "@/features/chat/attachments/rules";
import { FileLink } from "@/features/chat/items/media/FileLink";
import type { SharedFile, SkippedFile } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { sentLine } from "./files";

/** "Sent 3 files to River", expanding to the paths, and those that weren't sent and why. */
export function SentFiles({ name, sent, skipped }: { name: string; sent: readonly SharedFile[]; skipped: readonly SkippedFile[] }) {
  const [open, setOpen] = useState(false);
  const line = sentLine(name, sent) ?? `Sent no files to ${name}`;
  if (sent.length === 0 && skipped.length === 0) return null;

  return (
    <div className="flex flex-col gap-1 text-sm text-muted-foreground">
      <button type="button" onClick={() => setOpen(!open)} aria-expanded={open} className="flex w-fit items-center gap-1 hover:text-foreground">
        <ChevronRight className={cn("size-3.5 transition-transform", open && "rotate-90")} />
        {line}
        {skipped.length > 0 && ` · ${skipped.length} not sent`}
      </button>
      {open && (
        <ul className="selectable flex flex-col gap-0.5 pl-5 font-mono text-[13px]">
          {sent.map((f) => (
            <li key={f.path} className="flex gap-3">
              <FileLink fileRef={{ path: f.path }} className="min-w-0 truncate text-foreground">
                {f.path}
              </FileLink>
              <span className="shrink-0 tabular-nums">{formatBytes(f.bytes)}</span>
            </li>
          ))}
          {skipped.map((s) => (
            <li key={`${s.path}:${s.reason}`} className="truncate">
              <span className="line-through">{s.path}</span> · {s.reason}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
