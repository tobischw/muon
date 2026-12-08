import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Check, Copy, FolderOpen } from "lucide-react";
import { Suspense, useEffect, useMemo, useState, type ReactNode } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { revealImage } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import type { FileTarget } from "@/store/ui";
import { ArtifactBadge } from "@/features/artifacts/ArtifactBadge";
import { artifactLabel } from "@/features/artifacts/kind";
import { Loaded } from "@/features/artifacts/Loaded";
import { Markdown } from "@/features/chat/items/Markdown";
import { PathBreadcrumbs } from "@/features/breadcrumbs/PathBreadcrumbs";
import { WorktreeFiles } from "@/features/chat/items/media/WorktreeFiles";
import { TranscriptAgentContext } from "@/features/chat/transcript-agent";
import { CodeView } from "@/features/inspector/monaco";
import { MermaidCanvas } from "@/features/mermaid/MermaidCanvas";
import { usePreviewMappings } from "@/features/extensions/contributions/previews";
import { ExtensionPreview } from "@/features/extensions/host/ExtensionPreview";
import { codePreviewsFor, previewMode } from "@/features/extensions/host/previews";
import { useExtensions } from "@/features/extensions/store";
import { UI_SETTINGS, usePreferences, useSetting } from "@/features/preferences/store";
import { rememberedMode, withChoice, type Associations } from "./associations";
import { htmlPreviewUrl } from "./html-frame";
import { previewIcon } from "./icons";
import { hasSourceView, isTextKind, previewKind, type PreviewKind } from "./kind";
import { Segmented } from "@/components/Segmented";
import { useFileAsset, useFileText } from "./use-file";

/** Built-in modes, or an extension's code preview (`ext:<extensionId>/<previewId>`). */
type Mode = "preview" | "source" | `ext:${string}`;
const MODE_LABELS = { preview: "Preview", source: "Source" } as const;
const NO_PREVIEWS: never[] = [];
const NO_ASSOCIATIONS: Associations = {};

export interface FilePreviewProps {
  agentId: AgentId;
  /** A worktree path, or an `artifact:` path. */
  path: string;
  /** A session artifact: dashed lines and the Artifact badge. */
  ephemeral: boolean;
  /** Re-reads the file whenever it changes. */
  version: number;
  /** A line to reveal. Opening at a line shows the source. */
  target?: FileTarget | null;
  /** Host controls at the end of the header, e.g. a close button. */
  actions?: ReactNode;
}

/**
 * A file at full size, filling its container: rendered where that helps (markdown, HTML,
 * SVG, Mermaid, images), in the code view otherwise, with a Preview | Source toggle where both make sense.
 */
export function FilePreview(props: FilePreviewProps) {
  // Paths in the file resolve against its agent, wherever the view is hosted.
  // Keyed so a host that reuses the view for another file starts fresh.
  return (
    <TranscriptAgentContext value={props.agentId}>
      <WorktreeFiles agentId={props.agentId}>
        <PreviewPane key={`${props.agentId}\0${props.path}`} {...props} />
      </WorktreeFiles>
    </TranscriptAgentContext>
  );
}

function PreviewPane({ agentId, path, ephemeral, version, target = null, actions }: FilePreviewProps) {
  const kind = previewKind(path, usePreviewMappings());
  // null until the user picks a mode here: then the remembered "Open with" choice applies, or Preview.
  const [chosen, setChosen] = useState<Mode | null>(target ? "source" : null);
  useEffect(() => {
    if (target) setChosen("source");
  }, [target]);
  const associations = useSetting<Associations>(UI_SETTINGS.previewAssociations, NO_ASSOCIATIONS);

  const contributed = useExtensions((s) => s.contributions?.previews ?? NO_PREVIEWS);
  const codePreviews = useMemo(() => codePreviewsFor(path, contributed), [path, contributed]);
  const modes = useMemo(() => {
    const labels: Partial<Record<Mode, string>> = { preview: MODE_LABELS.preview };
    if (hasSourceView(kind) || codePreviews.main) labels.source = MODE_LABELS.source;
    for (const option of codePreviews.options) labels[previewMode(option)] = option.title;
    return labels as Record<Mode, string>;
  }, [kind, codePreviews]);
  const mode = chosen ?? (rememberedMode(associations, path, Object.keys(modes)) as Mode | null) ?? "preview";
  const choose = (next: Mode) => {
    setChosen(next);
    const remembered = withChoice(associations, path, next);
    if (remembered) void usePreferences.getState().set(UI_SETTINGS.previewAssociations, remembered);
  };

  const sourceView = "source" in modes;
  // A header when there's a choice to make or something to do: a mode to pick, or the host's
  // actions (a worktree file's "Chat about file"), which every file type gets.
  const header = ephemeral || Object.keys(modes).length > 1 || Boolean(actions);
  const shown: PreviewKind = mode === "source" && sourceView ? "code" : kind;
  const body = { agentId, path, version, ephemeral };
  const extensionPreview = mode === "preview" ? codePreviews.main : (codePreviews.options.find((o) => previewMode(o) === mode) ?? null);

  return (
    <div className="flex h-full min-h-0 flex-col bg-background">
      {header && (
        <PreviewHeader agentId={agentId} path={path} kind={kind} ephemeral={ephemeral}>
          {Object.keys(modes).length > 1 && <Segmented options={modes} value={mode} onChange={choose} />}
          {isTextKind(kind) && <CopyButton agentId={agentId} path={path} />}
          {actions}
        </PreviewHeader>
      )}
      <div className="min-h-0 flex-1">
        {extensionPreview ? (
          <ExtensionPreview preview={extensionPreview} agentId={agentId} path={path} version={version} />
        ) : (
          <PreviewBody kind={shown} target={target} {...body} />
        )}
      </div>
    </div>
  );
}

interface PreviewHeaderProps {
  agentId: AgentId;
  path: string;
  kind: PreviewKind;
  ephemeral: boolean;
  children: ReactNode;
}

function PreviewHeader({ agentId, path, kind, ephemeral, children }: PreviewHeaderProps) {
  const Icon = previewIcon(kind);
  // Artifacts are not in the worktree, so their segments have no folder to list.
  const threadId = useAgents((s) => (ephemeral ? null : (s.agents[agentId]?.info.rootId ?? agentId)));
  return (
    <header className={cn("flex h-10 shrink-0 items-center gap-2 border-b px-3", ephemeral && "border-dashed")}>
      <Icon className="size-4 shrink-0 text-muted-foreground" />
      <PathBreadcrumbs path={path} threadId={threadId} />
      {ephemeral && <ArtifactBadge />}
      <span className="flex-1" />
      {children}
    </header>
  );
}

function CopyButton({ agentId, path }: { agentId: AgentId; path: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const id = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(id);
  }, [copied]);

  const copy = () =>
    api
      .readFile(agentId, path)
      .then((text) => navigator.clipboard.writeText(text))
      .then(
        () => setCopied(true),
        (err: unknown) => toast.error("Couldn't copy the file", { description: String(err) }),
      );

  return (
    <Button size="xs" variant="ghost" onClick={() => void copy()}>
      {copied ? <Check /> : <Copy />}
      Copy
    </Button>
  );
}

interface BodyProps {
  agentId: AgentId;
  path: string;
  version: number;
  ephemeral: boolean;
}

/** How a kind renders at full size; "code" doubles as the Source view. */
function PreviewBody({ kind, target, ...props }: BodyProps & { kind: PreviewKind; target: FileTarget | null }) {
  switch (kind) {
    case "markdown":
      return <MarkdownBody {...props} />;
    case "mermaid":
      return <MermaidBody {...props} />;
    case "html":
      return <HtmlBody {...props} />;
    case "svg":
    case "image":
      return <ImageBody {...props} />;
    case "code":
      return <SourceBody target={target} {...props} />;
    case "binary":
      return <CantPreview {...props} />;
  }
}

function MarkdownBody({ agentId, path, version }: BodyProps) {
  const load = useFileText(agentId, path, version);
  return (
    <Loaded load={load} failed="Couldn't read this file.">
      {(text) => (
        <div className="h-full overflow-y-auto">
          <div className="mx-auto max-w-3xl px-6 py-5">
            <Markdown text={text} html filePath={path} />
          </div>
        </div>
      )}
    </Loaded>
  );
}

function MermaidBody({ agentId, path, version }: BodyProps) {
  const load = useFileText(agentId, path, version);
  return (
    <Loaded load={load} failed="Couldn't read this file.">
      {(code) => <MermaidCanvas code={code} />}
    </Loaded>
  );
}

/** Agent-written HTML runs scripts, but in an opaque origin with no network: no access to the app or anything else. */
function HtmlBody({ agentId, path, version }: BodyProps) {
  return (
    <iframe
      sandbox="allow-scripts"
      src={htmlPreviewUrl(agentId, path, version)}
      title={artifactLabel(path)}
      className="h-full w-full border-0 bg-white"
    />
  );
}

function ImageBody(props: BodyProps) {
  const { agentId, path, version, ephemeral } = props;
  const load = useFileAsset(agentId, path, version);
  if (load.status === "error") return <CantPreview {...props} />;
  return (
    <Loaded load={load}>
      {(src) => (
        <div className="grid h-full place-items-center overflow-auto bg-muted/30 p-4">
          <img
            src={src}
            alt={artifactLabel(path)}
            onLoad={revealImage}
            className={cn("fade-on-load max-h-full max-w-full rounded-md border object-contain", ephemeral && "border-dashed")}
          />
        </div>
      )}
    </Loaded>
  );
}

function SourceBody(props: BodyProps & { target: FileTarget | null }) {
  const { agentId, path, version, target } = props;
  const load = useFileText(agentId, path, version);
  // Text that isn't UTF-8 fails to read: most likely a binary file.
  if (load.status === "error") return <CantPreview {...props} />;
  return (
    <Loaded load={load}>
      {(text) => (
        <Suspense fallback={<p className="p-4 text-sm text-muted-foreground">Loading editor…</p>}>
          <CodeView path={path} value={text} target={target} />
        </Suspense>
      )}
    </Loaded>
  );
}

/** A calm dead end for files Muon can't show, with a way out to Finder for worktree files. */
function CantPreview({ agentId, path, ephemeral }: BodyProps) {
  const name = artifactLabel(path).split("/").pop() ?? path;
  const root = useAgents((s) => {
    const rootId = s.agents[agentId]?.info.rootId;
    return rootId ? (s.agents[rootId]?.info.cwd ?? null) : null;
  });
  const reveal = (dir: string) =>
    revealItemInDir(`${dir.replace(/\/$/, "")}/${path}`).catch((err: unknown) =>
      toast.error("Couldn't reveal the file", { description: String(err) }),
    );

  return (
    <div className="grid h-full place-items-center p-6">
      <div className="flex flex-col items-center gap-3 text-sm text-muted-foreground">
        <p>
          Can't preview <span className="font-mono text-foreground/80">{name}</span>
        </p>
        {!ephemeral && root && (
          <Button size="sm" variant="outline" onClick={() => void reveal(root)}>
            <FolderOpen />
            Reveal in Finder
          </Button>
        )}
      </div>
    </div>
  );
}
