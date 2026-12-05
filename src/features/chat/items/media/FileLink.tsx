import type { KeyboardEvent, MouseEvent, ReactNode } from "react";
import { isArtifactPath } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { ARTIFACT_HINT } from "@/features/artifacts/ArtifactBadge";
import type { FileRef } from "./file-refs";
import { openFileRef } from "./open-file-ref";
import { useWorktreeAgent } from "./worktree";

/**
 * Opens a file reference. A span rather than a button so it can sit inside other
 * controls (a tool row's header is itself a button). Artifacts get a dashed underline.
 */
export function FileLink({ fileRef, className, children }: { fileRef: FileRef; className?: string; children: ReactNode }) {
  const agentId = useWorktreeAgent();
  const artifact = isArtifactPath(fileRef.path);
  const open = (e: MouseEvent | KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
    openFileRef(agentId, fileRef);
  };
  const target = `${fileRef.path}${fileRef.line ? `:${fileRef.line}` : ""}`;

  return (
    <span
      role="link"
      tabIndex={0}
      title={artifact ? `Open ${target} · ${ARTIFACT_HINT}` : `Open ${target}`}
      onClick={open}
      onKeyDown={(e) => e.key === "Enter" && open(e)}
      className={cn(
        "cursor-pointer underline decoration-current/30 underline-offset-2 transition-colors hover:decoration-current",
        artifact && "decoration-dashed",
        className,
      )}
    >
      {children}
    </span>
  );
}
