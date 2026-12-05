import { useState } from "react";
import { isArtifactPath, type AgentId } from "@/lib/protocol";
import { revealImage } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { artifactLabel } from "@/features/artifacts/kind";
import { FileLink } from "@/features/chat/items/media/FileLink";
import { ImageLightbox } from "@/features/chat/items/media/ImageLightbox";
import { useLazyAsset } from "@/features/chat/items/media/use-asset";
import { useWidget } from "./context";
import { isWebUrl } from "./format";

const IMAGE = "fade-on-load block max-w-full rounded-md border object-contain";

/** An image from the web, the worktree or an artifact. Worktree and artifact images open in the lightbox. */
export function ImageNode({ src, alt }: { src: string; alt: string | null }) {
  const { agentId, compact } = useWidget();
  const image = cn(IMAGE, compact ? "max-h-40" : "max-h-80");
  return isWebUrl(src) ? (
    <img src={src} alt={alt ?? ""} draggable={false} onLoad={revealImage} className={cn(image, "w-fit")} />
  ) : (
    <AssetImage agentId={agentId} path={src} alt={alt ?? artifactLabel(src)} image={image} />
  );
}

function AssetImage({ agentId, path, alt, image }: { agentId: AgentId; path: string; alt: string; image: string }) {
  const [ref, asset] = useLazyAsset<HTMLDivElement>(agentId, path);
  const [broken, setBroken] = useState(false);
  const [open, setOpen] = useState(false);

  if (asset.status === "error" || broken) {
    return (
      <span className="w-fit font-mono text-xs text-muted-foreground">
        <FileLink fileRef={{ path }}>{artifactLabel(path)}</FileLink>
      </span>
    );
  }
  return (
    <div ref={ref} className={cn("w-fit min-w-0", asset.status !== "ready" && "h-32 w-48 rounded-md bg-muted")}>
      {asset.status === "ready" && (
        <button type="button" title={path} onClick={() => setOpen(true)} className="block max-w-full">
          <img
            src={asset.src}
            alt={alt}
            draggable={false}
            onLoad={revealImage}
            onError={() => setBroken(true)}
            className={cn(image, isArtifactPath(path) && "border-dashed")}
          />
        </button>
      )}
      {open && <ImageLightbox images={[{ agentId, path, caption: alt }]} index={0} onIndexChange={() => undefined} onClose={() => setOpen(false)} />}
    </div>
  );
}
