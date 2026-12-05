import type { AgentId, Attachment } from "@/lib/protocol";
import { FileLink } from "../items/media/FileLink";
import { ImageStrip } from "../items/media/ImageStrip";
import { ATTACHMENT_ICON } from "./icons";
import { formatBytes } from "./rules";

/** Files sent with a user message: image thumbnails that open the lightbox, chips that open the saved artifact. */
export function MessageAttachments({ agentId, attachments }: { agentId: AgentId; attachments: readonly Attachment[] }) {
  const images = attachments.filter((a) => a.kind === "image").map((a) => a.path);
  const files = attachments.filter((a) => a.kind !== "image");
  if (attachments.length === 0) return null;

  return (
    <div className="flex flex-col items-end gap-2">
      {images.length > 0 && <ImageStrip agentId={agentId} paths={images} className="justify-end" />}
      {files.length > 0 && (
        <div className="flex flex-wrap justify-end gap-2">
          {files.map((file) => (
            <FileChip key={file.path} file={file} />
          ))}
        </div>
      )}
    </div>
  );
}

function FileChip({ file }: { file: Attachment }) {
  const Icon = ATTACHMENT_ICON[file.kind];
  return (
    <FileLink
      fileRef={{ path: file.path }}
      className="flex h-8 max-w-64 items-center gap-1.5 rounded-md border border-dashed px-2.5 text-xs no-underline hover:bg-muted"
    >
      <Icon className="size-3.5 shrink-0 text-muted-foreground" />
      <span className="truncate">{file.name}</span>
      <span className="shrink-0 text-muted-foreground tabular-nums">{formatBytes(file.bytes)}</span>
    </FileLink>
  );
}
