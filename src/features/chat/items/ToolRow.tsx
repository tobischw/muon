import { FileDiff, Loader2, SquareTerminal } from "lucide-react";
import type { ReactNode } from "react";
import { isArtifactPath, type ProcessInfo, type ToolCall, type ToolResult, type WebSource } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { ArtifactBadge } from "@/features/artifacts/ArtifactBadge";
import { ArtifactCard } from "@/features/artifacts/ArtifactCard";
import { openLink } from "@/features/browser/open";
import { openDiff } from "@/features/diffs/open";
import { artifactPathsOf } from "@/features/artifacts/touches";
import { openProcess } from "@/features/processes/actions";
import { ProcessLine } from "@/features/processes/ProcessLine";
import { isRunning, selectProcessForCall } from "@/features/processes/processes";
import { toolIcon } from "../tool-icons";
import { Expandable } from "./Expandable";
import { ImageStrip } from "./media/ImageStrip";
import { LinkedText } from "./media/LinkedText";
import { PatchDiff } from "./media/PatchDiff";
import { ScreenshotStep } from "./media/ScreenshotStep";
import { showsAsCard } from "./media/screenshots";
import { useWorktreeAgent } from "./media/worktree";
import { summaryShows } from "./tool-summary";
import { callTitle, commandOf } from "./tool-title";
import { hostOf } from "./web-sources";

export function ToolRow({ call, result }: { call: ToolCall; result: ToolResult | null }) {
  const Icon = toolIcon(call.name);
  const agentId = useWorktreeAgent();
  const process = useAgents((s) => (call.name === "bash" ? selectProcessForCall(s, call.id) : undefined));
  // Screenshots are the point of their step: a picture, not a line. Failures stay compact rows.
  if (agentId && showsAsCard(call, result)) return <ScreenshotStep agentId={agentId} call={call} result={result} />;
  const touchesArtifact = artifactPathsOf(call, result).length > 0;
  const writtenArtifact = result?.ok && result.patch && isArtifactPath(result.patch.path) ? result.patch.path : null;
  const patchPath = result?.patch?.path;
  const openStepDiff = agentId && patchPath ? () => openDiff(agentId, patchPath, { callId: call.id }) : undefined;

  return (
    <div className="group/tool">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <Expandable
            header={
              <>
                <Icon className="size-4 shrink-0" />
                {/* A command shows as what it's for; hovering shows the command itself. */}
                <span className="min-w-0 truncate" title={commandOf(call) ?? undefined}>
                  <LinkedText text={callTitle(call)} quiet />
                </span>
              </>
            }
            meta={
              <>
                {touchesArtifact && <ArtifactBadge />}
                {result ? (
                  <span
                    className={cn(
                      "shrink-0 font-mono text-xs tabular-nums transition-opacity",
                      result.ok ? "text-muted-foreground" : "text-status-failed",
                      summaryShows(result, call.name) === "hover" && "opacity-0 group-hover:opacity-100",
                    )}
                  >
                    {result.summary}
                  </span>
                ) : (
                  <Loader2 className="size-3.5 shrink-0 animate-spin text-status-working" />
                )}
              </>
            }
            body={toolBody(call, result, openStepDiff)}
          />
        </div>
        {openStepDiff && <DiffButton onClick={openStepDiff} />}
        {process && !process.background && isRunning(process) && <OutputButton process={process} />}
      </div>
      {process?.background && <ProcessLine process={process} className="mt-0.5 ml-[26px]" />}
      {agentId && result && result.images.length > 0 && (
        <ImageStrip agentId={agentId} paths={result.images} className="mt-1.5 mb-1 pl-[26px]" />
      )}
      {agentId && writtenArtifact && <ArtifactCard agentId={agentId} path={writtenArtifact} className="mt-1.5 mb-1" />}
    </div>
  );
}

/** The pages a web search found or a read opened: titles linking out, with their sites. */
function SourceLinks({ links }: { links: WebSource[] }) {
  return (
    <ul className="selectable space-y-1 text-[13px]">
      {links.map((link) => (
        <li key={link.url} className="flex min-w-0 items-baseline gap-2">
          <a
            href={link.url}
            title={link.url}
            onClick={(e) => {
              e.preventDefault();
              openLink(link.url, { metaKey: e.metaKey });
            }}
            className="min-w-0 truncate hover:underline"
          >
            {link.title || link.url}
          </a>
          <span className="shrink-0 text-xs text-muted-foreground">{hostOf(link.url)}</span>
        </li>
      ))}
    </ul>
  );
}

/** Opens a running command's live output; the row itself only shows it once the command ends. */
function OutputButton({ process }: { process: ProcessInfo }) {
  return (
    <button
      type="button"
      onClick={() => openProcess(process)}
      className="flex h-7 shrink-0 items-center gap-1 text-xs text-muted-foreground hover:text-foreground"
    >
      <SquareTerminal className="size-3.5" />
      Output
    </button>
  );
}

/** Opens the edit in the diff editor; shows when the row is hovered. */
function DiffButton({ onClick }: { onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label="Open diff"
      title="Open diff"
      className="grid size-7 shrink-0 place-items-center rounded text-muted-foreground opacity-0 transition-opacity group-hover/tool:opacity-100 hover:bg-accent hover:text-foreground focus-visible:opacity-100"
    >
      <FileDiff className="size-3.5" />
    </button>
  );
}

/** An edit shows its diff; anything else shows its input and output. Undefined when there's nothing to show. */
function toolBody(call: ToolCall, result: ToolResult | null, onOpenDiff?: () => void): ReactNode {
  if (result?.patch) return <PatchDiff patch={result.patch} onOpen={onOpenDiff} />;
  if (result?.links?.length) return <SourceLinks links={result.links} />;
  const output = [call.detail, result?.output].filter(Boolean).join("\n\n");
  if (!output) return undefined;
  return (
    <pre className="selectable max-h-80 overflow-auto font-mono text-[12.5px] leading-relaxed whitespace-pre-wrap text-muted-foreground">
      {output}
    </pre>
  );
}
