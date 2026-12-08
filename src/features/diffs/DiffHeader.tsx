import { FileDiff } from "lucide-react";
import type { ReactNode } from "react";
import type { AgentId } from "@/lib/protocol";
import { PathBreadcrumbs } from "@/features/breadcrumbs/PathBreadcrumbs";

interface DiffHeaderProps {
  path: string;
  /** The thread whose worktree holds the file; without it the path's segments are plain text. */
  threadId?: AgentId | null;
  label?: string;
  children?: ReactNode;
}

/** A diff's title bar: the file, what change it is, then controls. */
export function DiffHeader({ path, threadId, label, children }: DiffHeaderProps) {
  return (
    <header className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
      <FileDiff className="size-4 shrink-0 text-muted-foreground" />
      <PathBreadcrumbs path={path} threadId={threadId} />
      {label && <span className="shrink-0 text-xs text-muted-foreground">{label}</span>}
      <span className="flex-1" />
      {children}
    </header>
  );
}
