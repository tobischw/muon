// What a shared project's owner and admins can do to the people in it, quickly, and the lines
// everyone sees about it (docs/multiplayer/ux.md §10, §11). Pure.
import type { HostNoticeKind, MemberInfo, Role } from "@/lib/protocol";
import { canManage, type Computer } from "./people";

/** What the person looking can do to `member`, from their avatar or the Multiplayer panel. */
export interface PersonActions {
  /** Close their sessions now; they stay a member and can come back. */
  disconnect: boolean;
  /** Take them out of the project; they can't come back. */
  remove: boolean;
}

/**
 * Admins act on people below admin, the owner on anyone but themselves (protocol §4.1). Only someone
 * connected can be disconnected.
 */
export function personActions(actor: Role | null, member: MemberInfo, isYou: boolean, online: boolean): PersonActions {
  const manage = !isYou && canManage(actor, member);
  return { disconnect: manage && online, remove: manage };
}

/** Stopping a share is the owner's, on the Mac that shares the project. */
export function canStopSharing(computer: Computer | null): boolean {
  return computer?.mine === true;
}

/** A confirmation: its title, the lines under it, and the button that goes ahead. */
export interface ConfirmText {
  title: string;
  lines: string[];
  action: string;
}

export function removeConfirm(member: string, project: string): ConfirmText {
  return { title: `Remove ${member} from ${project}?`, lines: ["Their running turns stop."], action: "Remove" };
}

/** Members are kept for sharing again; open invites are not. */
export function stopSharingConfirm(project: string): ConfirmText {
  return {
    title: `Stop sharing ${project}?`,
    lines: ["Everyone is disconnected now. Running turns on their accounts pause.", "Members are kept, so sharing again brings them back. Open invites are revoked."],
    action: "Stop sharing",
  };
}

export interface HostNoticeText {
  kind: HostNoticeKind;
  projectName?: string;
  by?: string;
}

/** The one line someone hears when a host removed them, stopped sharing, or disconnected them. */
export function hostNoticeLine({ kind, projectName, by }: HostNoticeText): string {
  switch (kind) {
    case "removed":
      if (!projectName) return by ? `${by} removed you.` : "You were removed.";
      return by ? `${by} removed you from ${projectName}.` : `You were removed from ${projectName}.`;
    case "unshared":
      if (!projectName) return by ? `${by} stopped sharing.` : "The host stopped sharing.";
      return by ? `${by} stopped sharing ${projectName}.` : `${projectName} isn't shared any more.`;
    case "disconnected":
      return by ? `${by} disconnected you.` : "You were disconnected.";
  }
}
