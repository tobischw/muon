import { Trash2 } from "lucide-react";
import type { AgentId } from "@/lib/protocol";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { useAgents } from "@/store/agents-store";
import { Button } from "@/components/ui/button";
import { revealImage } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { Markdown } from "@/features/chat/items/Markdown";
import { MermaidPreview } from "@/features/mermaid/Diagram";
import { ArtifactBadge } from "./ArtifactBadge";
import { artifactIcon } from "./icons";
import type { PreviewKind } from "@/features/preview/kind";
import { artifactKind, artifactLabel } from "./kind";
import { Loaded } from "./Loaded";
import { artifactMenu } from "./artifact-menu";
import { startPanelDrag } from "@/features/workspace/drag";
import { openArtifact } from "./open";
import { isArtifactDeleted, threadAgents } from "./touches";
import { htmlPreviewUrl } from "@/features/preview/html-frame";
import { useArtifactAsset, useArtifactText, useArtifactVersion } from "./use-artifact";

/** Fades text previews out at the bottom instead of cutting them off. */
const FADE = "[mask-image:linear-gradient(to_bottom,black_60%,transparent)]";

/** An artifact inline in the transcript: name, badge and a small live preview. Opens the full view. */
export function ArtifactCard({
  agentId,
  path,
  className,
}: {
  agentId: AgentId;
  path: string;
  className?: string;
}) {
  const kind = artifactKind(path);
  const Icon = artifactIcon(kind);
  const open = () => openArtifact(agentId, path);
  const deleted = useAgents((s) =>
    isArtifactDeleted(threadAgents(s.agents, agentId), path),
  );
  if (deleted) return <DeletedArtifact path={path} className={className} />;

  return (
    <ContextMenuFor items={() => artifactMenu(agentId, path)}>
      <div
        onClick={open}
        draggable
        onDragStart={(e) => startPanelDrag(e, { kind: "artifact", agentId, path })}
        className={cn(
          "cursor-pointer overflow-hidden rounded-lg border border-dashed transition-colors hover:bg-accent/40",
          className,
        )}
      >
        <div className="flex h-9 items-center gap-2.5 pr-1.5 pl-3">
          <Icon className="size-4 shrink-0 text-muted-foreground" />
          <span className="min-w-0 truncate font-mono text-[13px]" title={path}>
            {artifactLabel(path)}
          </span>
          <ArtifactBadge />
          <span className="flex-1" />
          <Button
            size="xs"
            variant="ghost"
            onClick={(e) => {
              e.stopPropagation();
              open();
            }}
          >
            Open
          </Button>
        </div>
        {/* Purely visual: clicks fall through to the card. */}
        <div
          aria-hidden
          className="pointer-events-none max-h-44 overflow-hidden border-t border-dashed select-none"
        >
          <CardPreview agentId={agentId} path={path} kind={kind} />
        </div>
      </div>
    </ContextMenuFor>
  );
}

/** What's left of an artifact the user deleted: its name, struck through. */
function DeletedArtifact({
  path,
  className,
}: {
  path: string;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex h-9 items-center gap-2.5 rounded-lg border border-dashed px-3 text-muted-foreground",
        className,
      )}
    >
      <Trash2 className="size-4 shrink-0" />
      <span
        className="min-w-0 truncate font-mono text-[13px] line-through"
        title={path}
      >
        {artifactLabel(path)}
      </span>
      <span className="text-xs">Deleted</span>
    </div>
  );
}

interface PreviewProps {
  agentId: AgentId;
  path: string;
}

function CardPreview({ kind, ...props }: PreviewProps & { kind: PreviewKind }) {
  switch (kind) {
    case "markdown":
      return <MarkdownPreview {...props} />;
    case "mermaid":
      return <MermaidCardPreview {...props} />;
    case "html":
      return <HtmlPreview {...props} />;
    case "svg":
    case "image":
      return <ImagePreview {...props} />;
    case "code":
      return <CodePreview {...props} />;
    case "binary":
      return (
        <p className={cn(PLACEHOLDER, "text-muted-foreground")}>No preview</p>
      );
  }
}

const PLACEHOLDER = "px-3 py-2 text-xs";

function firstLines(text: string, count: number): string {
  return text.split("\n", count).join("\n");
}

function MarkdownPreview({ agentId, path }: PreviewProps) {
  const load = useArtifactText(agentId, path);
  return (
    <Loaded load={load} className={PLACEHOLDER}>
      {(text) => (
        <div className={cn("px-4 py-3 [&_.markdown]:text-sm", FADE)}>
          <Markdown text={firstLines(text, 24)} />
        </div>
      )}
    </Loaded>
  );
}

function MermaidCardPreview({ agentId, path }: PreviewProps) {
  const load = useArtifactText(agentId, path);
  return (
    <Loaded load={load} className={PLACEHOLDER}>
      {(code) => <MermaidPreview code={code} className="h-44 p-3" />}
    </Loaded>
  );
}

/** The page laid out at twice the card's width, then scaled down to fit. */
function HtmlPreview({ agentId, path }: PreviewProps) {
  const version = useArtifactVersion(agentId, path);
  return (
    <div className="relative h-44 overflow-hidden bg-white">
      <iframe
        sandbox="allow-scripts"
        src={htmlPreviewUrl(agentId, path, version)}
        title={artifactLabel(path)}
        tabIndex={-1}
        className="absolute top-0 left-0 h-[200%] w-[200%] origin-top-left scale-50 border-0"
      />
    </div>
  );
}

function ImagePreview({ agentId, path }: PreviewProps) {
  const load = useArtifactAsset(agentId, path);
  return (
    <Loaded load={load} className={PLACEHOLDER}>
      {(src) => (
        <div className="flex h-44 items-center justify-center bg-muted/40 p-3">
          <img
            src={src}
            alt={artifactLabel(path)}
            onLoad={revealImage}
            className="fade-on-load max-h-full max-w-full rounded object-contain"
          />
        </div>
      )}
    </Loaded>
  );
}

function CodePreview({ agentId, path }: PreviewProps) {
  const load = useArtifactText(agentId, path);
  return (
    <Loaded load={load} className={PLACEHOLDER}>
      {(text) => (
        <pre
          className={cn(
            "px-4 py-3 font-mono text-[12px] leading-relaxed whitespace-pre text-muted-foreground",
            FADE,
          )}
        >
          {firstLines(text, 12)}
        </pre>
      )}
    </Loaded>
  );
}
