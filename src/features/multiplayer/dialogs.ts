// Which multiplayer dialog is open. Menus and ⌘K open them; `MultiplayerDialogs` shows them.
import { create } from "zustand";
import type { MemberInfo, ProjectId } from "@/lib/protocol";

export type MultiplayerDialog =
  | { kind: "share"; projectId: ProjectId }
  /** `invite`: a link Muon was opened with, filled in. */
  | { kind: "join"; invite?: string }
  | { kind: "leave"; projectId: ProjectId }
  | { kind: "remove"; projectId: ProjectId; member: MemberInfo }
  | { kind: "stopSharing"; projectId: ProjectId };

export const useMultiplayerDialog = create<{ open: MultiplayerDialog | null }>(() => ({ open: null }));

export function openMultiplayerDialog(dialog: MultiplayerDialog): void {
  useMultiplayerDialog.setState({ open: dialog });
}

export function closeMultiplayerDialog(): void {
  useMultiplayerDialog.setState({ open: null });
}
