import { ImageOff } from "lucide-react";
import { useState } from "react";
import type { AgentId } from "@/lib/protocol";
import { revealImage } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { useLazyAsset } from "./use-asset";

interface LazyImageProps {
  agentId: AgentId;
  path: string;
  alt: string;
  /** Tells rewrites of the same path apart, e.g. a modified time. */
  version?: number | string;
  /** The frame: size it, round it, border it. */
  className?: string;
  /** The image inside the frame, e.g. its object-fit. */
  imgClassName?: string;
}

/** An image read once it scrolls into view, fading in over a quiet placeholder. */
export function LazyImage({ agentId, path, alt, version, className, imgClassName }: LazyImageProps) {
  const [ref, asset] = useLazyAsset<HTMLDivElement>(agentId, path, version);
  // The src that failed to decode, so a new image (another path) gets its own chance.
  const [broken, setBroken] = useState<string | null>(null);
  const failed = asset.status === "error" || (asset.status === "ready" && asset.src === broken);

  return (
    <div ref={ref} className={cn("relative overflow-hidden bg-muted", className)}>
      {failed ? (
        <ImageOff aria-label={`Couldn't load ${alt}`} className="absolute top-1/2 left-1/2 size-4 -translate-1/2 text-muted-foreground/60" />
      ) : (
        asset.status === "ready" && (
          <img
            src={asset.src}
            alt={alt}
            draggable={false}
            onLoad={revealImage}
            onError={() => setBroken(asset.src)}
            className={cn("fade-on-load size-full object-cover object-top", imgClassName)}
          />
        )
      )}
    </div>
  );
}
