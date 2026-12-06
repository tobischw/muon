// The project menu's sharing items (docs/multiplayer/ux.md §3, §10, §11).
import { Share2, Users } from "lucide-react";
import { usePreferences } from "@/features/preferences/store";
import { useRunners } from "@/features/runners/store";
import { openPanel } from "@/features/workspace/open";
import type { MenuGroup } from "@/lib/menu";
import type { ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { openMultiplayerDialog } from "./dialogs";
import { atLeast, computerOf, roleIn } from "./people";
import { MULTIPLAYER_ENABLED } from "./use-people";

export function projectSharingItems(projectId: ProjectId): MenuGroup {
  if (usePreferences.getState().prefs?.values[MULTIPLAYER_ENABLED] !== true) return [];
  const runners = useRunners.getState().list;
  const computer = computerOf(projectId, runners);
  const role = roleIn(projectId, runners, useAgents.getState().shared[projectId]);
  // Your own projects can be shared; on someone else's computer, admins invite.
  const canShare = !computer || computer.mine || atLeast(role, "admin");
  return [
    canShare && { label: computer ? "Invite…" : "Share…", icon: Share2, onSelect: () => openMultiplayerDialog({ kind: "share", projectId }) },
    computer && { label: "Multiplayer", icon: Users, onSelect: () => openPanel({ kind: "people", projectId }) },
    computer && !computer.mine && { label: "Leave project…", destructive: true, onSelect: () => openMultiplayerDialog({ kind: "leave", projectId }) },
  ];
}
