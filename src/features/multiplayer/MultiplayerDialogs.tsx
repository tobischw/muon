import { RemoveMemberDialog, LeaveDialog } from "./ConfirmDialogs";
import { closeMultiplayerDialog, useMultiplayerDialog } from "./dialogs";
import { JoinDialog } from "./JoinDialog";
import { ShareDialog } from "./ShareDialog";

/** The open multiplayer dialog, if any. */
export function MultiplayerDialogs() {
  const open = useMultiplayerDialog((s) => s.open);
  if (!open) return null;
  switch (open.kind) {
    case "share":
      return <ShareDialog projectId={open.projectId} onClose={closeMultiplayerDialog} />;
    case "join":
      return <JoinDialog onClose={closeMultiplayerDialog} />;
    case "leave":
      return <LeaveDialog projectId={open.projectId} onClose={closeMultiplayerDialog} />;
    case "remove":
      return <RemoveMemberDialog projectId={open.projectId} member={open.member} onClose={closeMultiplayerDialog} />;
  }
}
