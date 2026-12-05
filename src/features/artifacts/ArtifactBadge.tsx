import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/**
 * Artifacts share one quiet visual language: dashed lines where other things are
 * solid, this badge, and this hint.
 */
export const ARTIFACT_HINT = "Session artifact · not saved to your project";

/** A small dashed "Artifact" label explaining, on hover, that the file is ephemeral. */
export function ArtifactBadge({ className }: { className?: string }) {
  return (
    <TooltipProvider delayDuration={400}>
      <Tooltip>
        <TooltipTrigger asChild>
          <span
            className={cn(
              "inline-flex shrink-0 items-center rounded border border-dashed border-muted-foreground/40 px-1.5 text-[11px] leading-4 font-medium text-muted-foreground",
              className,
            )}
          >
            Artifact
          </span>
        </TooltipTrigger>
        <TooltipContent>{ARTIFACT_HINT}</TooltipContent>
      </Tooltip>
    </TooltipProvider>
  );
}
