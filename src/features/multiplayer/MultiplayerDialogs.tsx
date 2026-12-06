import { RemoveMemberDialog, LeaveDialog, StopSharingDialog } from "./ConfirmDialogs";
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
      // Keyed by the invite: a link opened while the sheet is up starts it again with that link.
      return <JoinDialog key={open.invite ?? ""} invite={open.invite} onClose={closeMultiplayerDialog} />;
    case "leave":
      return <LeaveDialog projectId={open.projectId} onClose={closeMultiplayerDialog} />;
    case "remove":
      return <RemoveMemberDialog projectId={open.projectId} member={open.member} onClose={closeMultiplayerDialog} />;
    case "stopSharing":
      return <StopSharingDialog projectId={open.projectId} onClose={closeMultiplayerDialog} />;
  }
}
