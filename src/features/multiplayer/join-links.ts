// `muon://join#…` links Muon was opened with (docs/multiplayer/ux.md §4). The engine keeps the
// newest one until it's taken, so a link that started Muon is waiting when the window loads; the
// event covers a window that's already up. The link only fills in the join sheet.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api, onJoinLink } from "@/lib/api";
import { openMultiplayerDialog } from "./dialogs";

async function openTakenLink(): Promise<void> {
  const invite = await api.takeJoinLink();
  if (invite) openMultiplayerDialog({ kind: "join", invite });
}

/** Opens the join sheet for links opened from now on, and for one that started Muon. */
export async function followJoinLinks(): Promise<UnlistenFn> {
  const unlisten = await onJoinLink(() => void openTakenLink());
  await openTakenLink();
  return unlisten;
}
