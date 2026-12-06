import type { ChangedFile } from "@/lib/protocol";

/** One letter per kind of change, as git's short status shows it. */
export const STATUS_MARK: Record<ChangedFile["status"], string> = { added: "A", modified: "M", deleted: "D", renamed: "R" };
