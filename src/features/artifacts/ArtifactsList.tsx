import { useState } from "react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import type { AgentId, ArtifactFile } from "@/lib/protocol";
import { useNow } from "@/hooks/use-now";
import { Segmented } from "@/components/Segmented";
import { ARTIFACT_HINT } from "./kind";
import { ArtifactGallery } from "./ArtifactGallery";
import { formatRelative } from "@/lib/format";
import { formatBytes } from "./format";
import { isImageArtifact } from "./gallery";
import { artifactIcon } from "./icons";
import { artifactKind, artifactLabel } from "./kind";
import { Loaded } from "./Loaded";
import { artifactMenu } from "./artifact-menu";
import { startPanelDrag } from "@/features/workspace/drag";
import { openArtifact } from "./open";
import { useArtifactList } from "./use-artifact";

type View = "list" | "gallery";
const VIEW_LABELS: Record<View, string> = { list: "List", gallery: "Gallery" };

/** Every artifact of the thread `agentId` belongs to, as a list or, when it has images, a gallery. Fills its container. */
export function ArtifactsList({ agentId }: { agentId: AgentId }) {
  const list = useArtifactList(agentId);
  const now = useNow(true);
  // Unset until the user picks, so a thread's first image switches the default to the gallery.
  const [chosen, setChosen] = useState<View | null>(null);

  return (
    <div className="h-full overflow-y-auto p-2">
      <Loaded load={list} failed="Artifacts aren't available.">
        {(files) => {
          if (files.length === 0)
            return (
              <p className="p-2 text-sm text-muted-foreground">
                No artifacts in this thread yet.
              </p>
            );
          const hasImages = files.some((f) => isImageArtifact(f.path));
          const view = hasImages ? (chosen ?? "gallery") : "list";
          return (
            <>
              <div className="flex items-center gap-2 px-2 pt-1 pb-2">
                <p className="min-w-0 flex-1 truncate text-xs text-muted-foreground">
                  {ARTIFACT_HINT}
                </p>
                {hasImages && (
                  <Segmented
                    options={VIEW_LABELS}
                    value={view}
                    onChange={setChosen}
                  />
                )}
              </div>
              {view === "gallery" ? (
                <div className="px-1">
                  <ArtifactGallery agentId={agentId} files={files} now={now} />
                </div>
              ) : (
                <ul className="flex flex-col gap-1">
                  {files.map((file) => (
                    <li key={file.path}>
                      <ArtifactRow agentId={agentId} file={file} now={now} />
                    </li>
                  ))}
                </ul>
              )}
            </>
          );
        }}
      </Loaded>
    </div>
  );
}

function ArtifactRow({
  agentId,
  file,
  now,
}: {
  agentId: AgentId;
  file: ArtifactFile;
  now: number;
}) {
  const Icon = artifactIcon(artifactKind(file.path));
  return (
    <ContextMenuFor items={() => artifactMenu(agentId, file.path)}>
      <button
        type="button"
        title={file.path}
        onClick={() => openArtifact(agentId, file.path, { keep: false })}
        onDoubleClick={() => openArtifact(agentId, file.path)}
        draggable
        onDragStart={(e) => startPanelDrag(e, { kind: "artifact", agentId, path: file.path })}
        className="flex w-full items-center gap-2.5 rounded-md border border-dashed px-2.5 py-1.5 text-left transition-colors hover:bg-accent/50"
      >
        <Icon className="size-4 shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1 truncate font-mono text-[13px]">
          {artifactLabel(file.path)}
        </span>
        <span className="shrink-0 text-xs text-muted-foreground tabular-nums">
          {formatBytes(file.bytes)} · {formatRelative(file.modifiedAt, now)}
        </span>
      </button>
    </ContextMenuFor>
  );
}
