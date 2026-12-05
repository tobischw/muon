import { useMemo } from "react";
import { isArtifactPath, type Patch } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { ArtifactBadge } from "@/features/artifacts/ArtifactBadge";
import { FileLink } from "./FileLink";
import { patchRows, type DiffRow } from "./patch-rows";

const ROW_STYLE = {
  add: { sign: "+", row: "bg-status-done/12", gutter: "text-status-done" },
  del: { sign: "−", row: "bg-status-failed/12", gutter: "text-status-failed" },
  ctx: { sign: " ", row: "", gutter: "" },
};

/**
 * A file edit as a compact unified diff, for reading in place; `onOpen` opens it in the diff
 * editor. Artifact edits get a dashed frame and the badge.
 */
export function PatchDiff({ patch, onOpen }: { patch: Patch; onOpen?: () => void }) {
  const rows = useMemo(() => patchRows(patch), [patch]);
  const artifact = isArtifactPath(patch.path);

  return (
    <div className="flex flex-col gap-1.5">
      <span className="flex items-center gap-2">
        <FileLink fileRef={{ path: patch.path }} className="font-mono text-xs text-muted-foreground hover:text-foreground">
          {patch.path}
        </FileLink>
        {artifact && <ArtifactBadge />}
        {onOpen && (
          <button type="button" onClick={onOpen} className="ml-auto text-xs text-muted-foreground hover:text-foreground">
            Open diff
          </button>
        )}
      </span>
      <div
        className={cn(
          "selectable max-h-80 overflow-auto rounded-md border font-mono text-[12.5px] leading-relaxed",
          artifact && "border-dashed",
        )}
      >
        <div className="w-max min-w-full py-1">
          {rows.length === 0 ? (
            <div className="px-3 text-muted-foreground">No changes</div>
          ) : (
            rows.map((row, i) => <Row key={i} row={row} />)
          )}
        </div>
      </div>
    </div>
  );
}

function Row({ row }: { row: DiffRow }) {
  if (row.kind === "gap") return <div className="px-3 text-muted-foreground/60 select-none">⋯</div>;
  const style = ROW_STYLE[row.kind];
  return (
    <div className={cn("flex", style.row)}>
      <span className={cn("w-6 shrink-0 text-center select-none", style.gutter)}>{style.sign}</span>
      <span className="pr-3 whitespace-pre text-foreground/85">{row.text || " "}</span>
    </div>
  );
}
