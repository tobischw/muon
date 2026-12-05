import { Paperclip } from "lucide-react";
import { useRef, useState, type DragEvent, type ReactNode } from "react";
import { cn } from "@/lib/utils";
import { FILE_DROP_ATTR, hasFiles } from "./drop";
import { useAttachments } from "./store";

interface FileDropZoneProps {
  /** The composer that receives dropped files. */
  attachKey: string;
  className?: string;
  children: ReactNode;
}

/**
 * Attaches files dropped from the OS anywhere over a chat, with an overlay while they're over it.
 * Panel and tree drags don't carry files, so they pass straight through to the dock.
 */
export function FileDropZone({ attachKey, className, children }: FileDropZoneProps) {
  const add = useAttachments((s) => s.add);
  const [over, setOver] = useState(false);
  // dragenter/dragleave fire for every child crossed; count them to know when the drag really leaves.
  const depth = useRef(0);

  const onDragEnter = (e: DragEvent) => {
    if (!hasFiles(e.dataTransfer)) return;
    e.preventDefault();
    depth.current += 1;
    setOver(true);
  };
  const onDragOver = (e: DragEvent) => {
    if (!hasFiles(e.dataTransfer)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
  };
  const onDragLeave = (e: DragEvent) => {
    if (!hasFiles(e.dataTransfer)) return;
    depth.current = Math.max(0, depth.current - 1);
    if (depth.current === 0) setOver(false);
  };
  const onDrop = (e: DragEvent) => {
    if (!hasFiles(e.dataTransfer)) return;
    e.preventDefault();
    depth.current = 0;
    setOver(false);
    add(attachKey, Array.from(e.dataTransfer.files));
  };

  return (
    <div
      {...{ [FILE_DROP_ATTR]: "" }}
      onDragEnter={onDragEnter}
      onDragOver={onDragOver}
      onDragLeave={onDragLeave}
      onDrop={onDrop}
      className={cn("relative", className)}
    >
      {children}
      {over && (
        <div className="pointer-events-none absolute inset-2 z-20 grid place-items-center rounded-xl border-2 border-dashed border-foreground/40 bg-background/85 backdrop-blur-[2px]">
          <div className="flex flex-col items-center gap-2 text-sm text-muted-foreground">
            <Paperclip className="size-5" />
            Drop to attach
          </div>
        </div>
      )}
    </div>
  );
}
