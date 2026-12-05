import { FileDiff } from "lucide-react";
import type { ReactNode } from "react";

/** A diff's title bar: the file, what change it is, then controls. */
export function DiffHeader({ path, label, children }: { path: string; label?: string; children?: ReactNode }) {
  return (
    <header className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
      <FileDiff className="size-4 shrink-0 text-muted-foreground" />
      <span className="min-w-0 truncate font-mono text-[13px]" title={path}>
        {path}
      </span>
      {label && <span className="shrink-0 text-xs text-muted-foreground">{label}</span>}
      <span className="flex-1" />
      {children}
    </header>
  );
}
