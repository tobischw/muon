// What you can do with a project's sidebar folders where it runs (docs/multiplayer/protocol.md §4.2).
// On your own Mac, everything. In a project someone shares with you, the folders are everyone's:
// collaborators and up change them through its host. Grouping threads calls a model, so it runs only
// on the host, on its keys, as threads start. Pure.
import type { Role } from "@/lib/protocol";
import { atLeast, type Computer } from "@/features/multiplayer/people";

export interface FolderAccess {
  /** Make, rename, move and delete folders, and move threads between them. */
  edit: boolean;
  /** Group threads into folders now, and the setting that groups new ones. */
  group: boolean;
}

/** `computer` is where the project runs (null when nobody shares it); `role` is yours there. */
export function folderAccess(computer: Computer | null, role: Role | null): FolderAccess {
  if (computer === null || computer.mine) return { edit: true, group: true };
  return { edit: atLeast(role, "collaborator"), group: false };
}
