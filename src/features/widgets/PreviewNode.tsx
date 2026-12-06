import type { MouseEvent } from "react";
import { ExternalLink, Globe } from "lucide-react";
import { Button } from "@/components/ui/button";
import { isArtifactPath } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { openFileRef } from "@/features/chat/items/media/open-file-ref";
import { FilePreview } from "@/features/preview/FilePreview";
import { openLink } from "@/features/browser/open";
import { useWidget } from "./context";
import { framesInApp, iframeSandbox, previewHeight, previewUrl } from "./format";

/** The tallest a preview gets in the pinned card, which keeps a capped height of its own. */
const COMPACT_MAX_HEIGHT = 240;

/**
 * A live view of a local page (sandboxed iframe) or of a worktree file or artifact (the file
 * preview). Other web pages open in a browser tab, per the setting: frames stay on local hosts.
 */
export function PreviewNode({ target, height }: { target: string; height: number | null }) {
  const { compact } = useWidget();
  const url = previewUrl(target);
  const px = compact ? Math.min(previewHeight(height), COMPACT_MAX_HEIGHT) : previewHeight(height);
  return url ? <PagePreview url={url} height={px} /> : <FileView path={target} height={px} />;
}

function PagePreview({ url, height }: { url: string; height: number }) {
  return (
    <div className="flex min-w-0 flex-col overflow-hidden rounded-lg border">
      <header className="flex h-9 shrink-0 items-center gap-2 border-b pr-1.5 pl-3">
        <Globe className="size-3.5 shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground" title={url}>
          {url}
        </span>
        <OpenButton onClick={(e) => openLink(url, { metaKey: e.metaKey })} />
      </header>
      {framesInApp(url) ? (
        <iframe src={url} title={url} sandbox={iframeSandbox(url, window.location.origin)} style={{ height }} className="w-full border-0 bg-white" />
      ) : (
        <p className="px-3 py-2 text-sm text-muted-foreground">Use Open to view it.</p>
      )}
    </div>
  );
}

function FileView({ path, height }: { path: string; height: number }) {
  const { agentId, widget } = useWidget();
  const ephemeral = isArtifactPath(path);
  return (
    <div style={{ height }} className={cn("min-w-0 overflow-hidden rounded-lg border", ephemeral && "border-dashed")}>
      <FilePreview
        agentId={agentId}
        path={path}
        ephemeral={ephemeral}
        version={widget.version}
        actions={<OpenButton onClick={() => openFileRef(agentId, { path })} />}
      />
    </div>
  );
}

function OpenButton({ onClick }: { onClick: (e: MouseEvent) => void }) {
  return (
    <Button size="xs" variant="ghost" onClick={onClick}>
      <ExternalLink />
      Open
    </Button>
  );
}
