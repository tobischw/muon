import { useMemo, useState } from "react";
import type { AgentId, ArtifactFile } from "@/lib/protocol";
import {
  ImageLightbox,
  type LightboxImage,
} from "@/features/chat/items/media/ImageLightbox";
import { LazyImage } from "@/features/chat/items/media/LazyImage";
import { formatRelative } from "@/lib/format";
import { gallerySections } from "./gallery";
import { artifactLabel } from "./kind";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { startPanelDrag } from "@/features/workspace/drag";
import { artifactMenu } from "./artifact-menu";

interface ArtifactGalleryProps {
  agentId: AgentId;
  files: readonly ArtifactFile[];
  now: number;
}

/** The thread's images as a grid, screenshots first by day; each opens a lightbox over all of them. */
export function ArtifactGallery({ agentId, files, now }: ArtifactGalleryProps) {
  const sections = useMemo(() => gallerySections(files, now), [files, now]);
  const ordered = useMemo(() => sections.flatMap((s) => s.files), [sections]);
  const images = useMemo(
    (): LightboxImage[] =>
      ordered.map((f) => ({
        agentId,
        path: f.path,
        caption: artifactLabel(f.path),
        at: f.modifiedAt,
        version: f.modifiedAt,
      })),
    [agentId, ordered],
  );
  const [openAt, setOpenAt] = useState<number | null>(null);

  return (
    <div className="flex flex-col gap-4">
      {sections.map((section) => (
        <section key={section.label} aria-label={section.label}>
          <h3 className="px-1 pb-1.5 text-xs text-muted-foreground">
            {section.label}{" "}
            <span className="tabular-nums opacity-70">
              {section.files.length}
            </span>
          </h3>
          <ul className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-2">
            {section.files.map((file) => (
              <li key={file.path}>
                <GalleryTile
                  agentId={agentId}
                  file={file}
                  now={now}
                  onOpen={() => setOpenAt(ordered.indexOf(file))}
                />
              </li>
            ))}
          </ul>
        </section>
      ))}
      {openAt !== null && (
        <ImageLightbox
          images={images}
          index={openAt}
          onIndexChange={setOpenAt}
          onClose={() => setOpenAt(null)}
        />
      )}
    </div>
  );
}

function GalleryTile({
  agentId,
  file,
  now,
  onOpen,
}: {
  agentId: AgentId;
  file: ArtifactFile;
  now: number;
  onOpen: () => void;
}) {
  const label = artifactLabel(file.path);
  const name = label.split("/").pop() ?? label;
  // A click looks through all of them in the lightbox; the menu and dragging open one in a tab.
  return (
    <ContextMenuFor items={() => artifactMenu(agentId, file.path)}>
      <button
        type="button"
        onClick={onOpen}
        draggable
        onDragStart={(e) =>
          startPanelDrag(e, { kind: "artifact", agentId, path: file.path })
        }
        title={label}
        className="group relative block aspect-[16/10] w-full overflow-hidden rounded-md border border-dashed outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <LazyImage
          agentId={agentId}
          path={file.path}
          alt={name}
          version={file.modifiedAt}
          className="size-full"
        />
        <span className="pointer-events-none absolute inset-x-0 bottom-0 flex gap-2 bg-background/85 px-2 py-0.5 text-[11px] text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
          <span className="min-w-0 flex-1 truncate text-left font-mono">
            {name}
          </span>
          <span className="shrink-0 tabular-nums">
            {formatRelative(file.modifiedAt, now)}
          </span>
        </span>
      </button>
    </ContextMenuFor>
  );
}
