import { useState } from "react";
import { isArtifactPath, type AgentId } from "@/lib/protocol";
import { revealImage } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { artifactLabel } from "@/features/artifacts/kind";
import { FileLink } from "./FileLink";
import { ImageLightbox } from "./ImageLightbox";
import { useLazyAsset } from "./use-asset";

/** A row of image thumbnails from the agent's worktree or artifacts; each opens a lightbox over the row. */
export function ImageStrip({ agentId, paths, className }: { agentId: AgentId; paths: string[]; className?: string }) {
  const [openAt, setOpenAt] = useState<number | null>(null);
  return (
    <div className={cn("flex flex-wrap gap-2", className)}>
      {paths.map((path, i) => (
        <Thumbnail key={path} agentId={agentId} path={path} onOpen={() => setOpenAt(i)} />
      ))}
      {openAt !== null && (
        <ImageLightbox
          images={paths.map((path) => ({ agentId, path }))}
          index={openAt}
          onIndexChange={setOpenAt}
          onClose={() => setOpenAt(null)}
        />
      )}
    </div>
  );
}

function Thumbnail({ agentId, path, onOpen }: { agentId: AgentId; path: string; onOpen: () => void }) {
  const [ref, asset] = useLazyAsset<HTMLDivElement>(agentId, path);
  const [broken, setBroken] = useState(false);
  const name = artifactLabel(path).split("/").pop() ?? path;
  // Artifacts are ephemeral: dashed where worktree images are solid.
  const border = isArtifactPath(path) ? "border border-dashed" : "border";

  if (asset.status === "error" || broken) {
    return (
      <div className={cn("flex h-8 items-center rounded-md px-2.5 font-mono text-xs text-muted-foreground", border)}>
        <FileLink fileRef={{ path }}>{name}</FileLink>
      </div>
    );
  }

  return (
    <div
      ref={ref}
      className={cn("group relative h-[120px] overflow-hidden rounded-md bg-muted", border, asset.status !== "ready" && "w-40")}
    >
      {asset.status === "ready" && (
        <>
          <button type="button" onClick={onOpen} className="block h-full" title={path}>
            <img
              src={asset.src}
              alt={name}
              onLoad={revealImage}
              onError={() => setBroken(true)}
              className="fade-on-load h-full w-auto max-w-80 object-cover"
            />
          </button>
          <span className="pointer-events-none absolute inset-x-0 bottom-0 truncate bg-background/85 px-2 py-0.5 font-mono text-[11px] text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100">
            {name}
          </span>
        </>
      )}
    </div>
  );
}
