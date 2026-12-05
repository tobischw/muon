import { ChevronLeft, ChevronRight, FileCode } from "lucide-react";
import { useEffect, type KeyboardEvent } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { isArtifactPath, type AgentId } from "@/lib/protocol";
import { revealImage } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { artifactLabel } from "@/features/artifacts/kind";
import { RelativeTime } from "@/features/artifacts/RelativeTime";
import { openFileRef } from "./open-file-ref";
import { prefetchAsset, useAsset } from "./use-asset";

export interface LightboxImage {
  /** The agent the path resolves against (any agent of its thread). */
  agentId: AgentId;
  path: string;
  /** Shown as the title instead of the path, e.g. a screenshot's target. */
  caption?: string;
  /** A short note beside the time, e.g. "1280×800". */
  detail?: string;
  at?: number;
  /** Tells rewrites of the same path apart, e.g. a modified time. */
  version?: number;
}

interface ImageLightboxProps {
  images: readonly LightboxImage[];
  index: number;
  onIndexChange: (index: number) => void;
  onClose: () => void;
}

/** Images at full size, one at a time, with ←/→ between them and a way to open each where it lives. */
export function ImageLightbox({ images, index, onIndexChange, onClose }: ImageLightboxProps) {
  const image = images[index];
  const count = images.length;
  const go = (step: number) => {
    const next = index + step;
    if (next >= 0 && next < count) onIndexChange(next);
  };

  // Neighbors load ahead, so stepping through feels instant.
  useEffect(() => {
    for (const neighbor of [images[index - 1], images[index + 1]]) {
      if (neighbor) prefetchAsset(neighbor.agentId, neighbor.path, neighbor.version);
    }
  }, [images, index]);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "ArrowLeft") go(-1);
    else if (e.key === "ArrowRight") go(1);
    else return;
    e.preventDefault();
  };

  if (!image) return null;
  const artifact = isArtifactPath(image.path);

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent aria-describedby={undefined} onKeyDown={onKeyDown} className="gap-3 p-4 sm:max-w-[min(90vw,1200px)]">
        <div className="flex min-w-0 items-baseline gap-3 pr-8">
          <DialogTitle className="min-w-0 truncate font-mono text-sm font-normal text-foreground/90" title={image.path}>
            {image.caption ?? artifactLabel(image.path)}
          </DialogTitle>
          <span className="flex shrink-0 gap-2 text-xs text-muted-foreground tabular-nums">
            {image.detail && <span>{image.detail}</span>}
            {image.at !== undefined && <RelativeTime at={image.at} />}
          </span>
        </div>
        <FullImage image={image} />
        <div className="flex items-center gap-1">
          {count > 1 && (
            <>
              <Button size="icon-sm" variant="ghost" aria-label="Previous image" disabled={index === 0} onClick={() => go(-1)}>
                <ChevronLeft />
              </Button>
              <span className="min-w-12 text-center text-xs text-muted-foreground tabular-nums">
                {index + 1} / {count}
              </span>
              <Button size="icon-sm" variant="ghost" aria-label="Next image" disabled={index === count - 1} onClick={() => go(1)}>
                <ChevronRight />
              </Button>
            </>
          )}
          <span className="flex-1" />
          <DialogClose asChild>
            <Button size="sm" variant="outline" onClick={() => openFileRef(image.agentId, { path: image.path })}>
              <FileCode />
              {artifact ? "Open artifact" : "Open in Files"}
            </Button>
          </DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function FullImage({ image }: { image: LightboxImage }) {
  const asset = useAsset(image.agentId, image.path, image.version);
  const frame = cn("h-[75vh] w-full rounded-md border", isArtifactPath(image.path) && "border-dashed");
  if (asset.status !== "ready") {
    return (
      <div className={cn(frame, "grid place-items-center bg-muted/40 text-sm text-muted-foreground")}>
        {asset.status === "error" ? "Couldn't load this image." : null}
      </div>
    );
  }
  return (
    <img
      src={asset.src}
      alt={artifactLabel(image.path)}
      onLoad={revealImage}
      className={cn(frame, "fade-on-load bg-muted/20 object-contain")}
    />
  );
}
