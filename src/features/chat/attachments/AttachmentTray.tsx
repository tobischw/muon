import { X } from "lucide-react";
import { formatBytes } from "./rules";
import { ATTACHMENT_ICON } from "./icons";
import { useAttachments, useDraftAttachments, type DraftAttachment } from "./store";

/** The files attached to a composer's unsent message: thumbnails for images, chips for the rest. */
export function AttachmentTray({ attachKey }: { attachKey: string }) {
  const drafts = useDraftAttachments(attachKey);
  const remove = useAttachments((s) => s.remove);
  if (drafts.length === 0) return null;

  return (
    <div className="flex flex-wrap gap-2 px-3 pt-3">
      {drafts.map((draft) => (
        <TrayItem key={draft.id} draft={draft} onRemove={() => remove(attachKey, [draft.id])} />
      ))}
    </div>
  );
}

function TrayItem({ draft, onRemove }: { draft: DraftAttachment; onRemove: () => void }) {
  const { file, kind, previewUrl } = draft;
  const Icon = ATTACHMENT_ICON[kind];
  const removeButton = (
    <button
      type="button"
      aria-label={`Remove ${file.name}`}
      onClick={onRemove}
      className="absolute -top-1.5 -right-1.5 grid size-5 place-items-center rounded-full border bg-background text-muted-foreground opacity-0 shadow-xs transition-opacity group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100"
    >
      <X className="size-3" />
    </button>
  );

  if (previewUrl) {
    return (
      <div className="group relative size-14 shrink-0" title={`${file.name} · ${formatBytes(file.size)}`}>
        <img src={previewUrl} alt={file.name} className="size-full rounded-md border object-cover" />
        {removeButton}
      </div>
    );
  }
  return (
    <div className="group relative flex h-14 max-w-56 items-center gap-2 rounded-md border bg-muted/40 px-3" title={file.name}>
      <Icon className="size-4 shrink-0 text-muted-foreground" />
      <div className="min-w-0 text-xs">
        <div className="truncate font-medium">{file.name}</div>
        <div className="text-muted-foreground tabular-nums">{formatBytes(file.size)}</div>
      </div>
      {removeButton}
    </div>
  );
}
