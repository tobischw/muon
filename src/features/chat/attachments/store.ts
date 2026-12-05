// Files attached to each composer's unsent message, kept while its panel is hidden.
// Keyed by composer: a thread's id, or `newThreadKey(projectId)`.
import { toast } from "sonner";
import { create } from "zustand";
import type { AttachmentKind, ProjectId } from "@/lib/protocol";
import { LIMIT_MESSAGE, classifyFile, fitWithinLimits } from "./rules";

export interface DraftAttachment {
  id: string;
  file: File;
  kind: AttachmentKind;
  /** An object URL for image thumbnails; revoked when the attachment goes. */
  previewUrl: string | null;
}

interface AttachmentsStore {
  drafts: Record<string, DraftAttachment[]>;
  /** Adds what fits within the limits; toasts about the rest. */
  add: (key: string, files: readonly File[]) => void;
  remove: (key: string, ids: readonly string[]) => void;
}

const NONE: DraftAttachment[] = [];
let nextId = 0;

export const useAttachments = create<AttachmentsStore>((set, get) => ({
  drafts: {},
  add: (key, files) => {
    const current = get().drafts[key] ?? NONE;
    const { accepted, problem } = fitWithinLimits(current.map((d) => d.file), files);
    if (problem) toast.error("Some files weren't attached", { description: LIMIT_MESSAGE[problem] });
    if (accepted.length === 0) return;
    const added = accepted.map(draftFor);
    set((s) => ({ drafts: { ...s.drafts, [key]: [...(s.drafts[key] ?? NONE), ...added] } }));
  },
  remove: (key, ids) =>
    set((s) => {
      const list = s.drafts[key] ?? NONE;
      list.filter((d) => ids.includes(d.id)).forEach(revoke);
      return { drafts: { ...s.drafts, [key]: list.filter((d) => !ids.includes(d.id)) } };
    }),
}));

/** A composer's attachments; a stable empty list when it has none. */
export function useDraftAttachments(key: string): DraftAttachment[] {
  return useAttachments((s) => s.drafts[key] ?? NONE);
}

export function newThreadKey(projectId: ProjectId): string {
  return `new:${projectId}`;
}

function draftFor(file: File): DraftAttachment {
  const kind = classifyFile(file.name, file.type);
  return { id: `a${++nextId}`, file, kind, previewUrl: kind === "image" ? URL.createObjectURL(file) : null };
}

function revoke(draft: DraftAttachment): void {
  if (draft.previewUrl) URL.revokeObjectURL(draft.previewUrl);
}
