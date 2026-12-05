import { useEffect, useRef } from "react";
import { cn } from "@/lib/utils";
import { endRename, renameThread } from "./rename-thread";

/** How long after opening a lost focus is taken back: the context menu returns focus to the row as it closes. */
const FOCUS_GRACE_MS = 400;

/** Edits a thread's name in place of its title. Enter or leaving saves; Escape cancels. */
export function RenameField({ agentId, title, className }: { agentId: string; title: string; className?: string }) {
  const input = useRef<HTMLInputElement>(null);
  const openedAt = useRef(0);
  const done = useRef(false);

  const finish = (save: boolean) => {
    if (done.current) return;
    done.current = true;
    if (save) void renameThread(agentId, input.current?.value ?? title, title);
    else endRename();
  };

  useEffect(() => {
    openedAt.current = Date.now();
    input.current?.focus();
    input.current?.select();
  }, []);

  return (
    <input
      ref={input}
      aria-label="Thread name"
      defaultValue={title}
      spellCheck={false}
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") finish(true);
        else if (e.key === "Escape") finish(false);
      }}
      onBlur={(e) => {
        if (Date.now() - openedAt.current < FOCUS_GRACE_MS) e.currentTarget.focus();
        else finish(true);
      }}
      className={cn(
        "-mx-1 min-w-0 flex-1 rounded-sm bg-background px-1 outline-none ring-1 ring-border focus:ring-foreground/30",
        className,
      )}
    />
  );
}
