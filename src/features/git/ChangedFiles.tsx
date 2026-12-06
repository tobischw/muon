import { FileName } from "@/features/inspector/ChangesPanel";
import { STATUS_MARK } from "@/features/inspector/file-status";
import { openPanel } from "@/features/workspace/open";
import type { ChangedFile, ProjectId } from "@/lib/protocol";

interface ChangedFilesProps {
  projectId: ProjectId;
  files: ChangedFile[];
  /** The commits compared; `from` absent when every file is new. */
  from?: string;
  to: string;
  /** Which change the diff tabs show, e.g. a short commit id. */
  label: string;
}

/** Files that changed between two commits; each opens its diff. */
export function ChangedFiles({ projectId, files, from, to, label }: ChangedFilesProps) {
  if (files.length === 0) return <p className="px-3 py-2 text-sm text-muted-foreground">No files changed.</p>;
  return (
    <ul className="py-1">
      {files.map((f) => (
        <li key={f.path}>
          <button
            type="button"
            onClick={() => openPanel({ kind: "gitDiff", projectId, path: f.path, from, to, label })}
            onDoubleClick={() => openPanel({ kind: "gitDiff", projectId, path: f.path, from, to, label }, { keep: true })}
            title={f.path}
            className="flex h-7 w-full items-center gap-2 px-3 text-left font-mono text-[12.5px] hover:bg-accent/60"
          >
            <span className="w-3 text-muted-foreground">{STATUS_MARK[f.status]}</span>
            <FileName path={f.path} />
            <span className="ml-auto shrink-0 text-[11px] tabular-nums">
              <span className="text-status-done">+{f.additions}</span> <span className="text-status-failed">−{f.deletions}</span>
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}
