import { useEffect, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import type { MemberEntry, ProjectId, Role } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useWorkspace } from "@/store/workspace";
import { Choice } from "./Choice";
import { openMultiplayerDialog } from "./dialogs";
import { canManage, memberControls, ROLE_LABEL } from "./people";
import { PersonAvatar } from "./PersonAvatar";
import { useComputer, useRole, useSharedProject, useYou } from "./use-people";

/** Who's in a shared project, their roles and the invites out (ux §10). */
export function People({ projectId }: { projectId: ProjectId }) {
  const name = useWorkspace((s) => s.projects.find((p) => p.id === projectId)?.name ?? "");
  const computer = useComputer(projectId);
  const project = useSharedProject(projectId);
  const role = useRole(projectId);
  const you = useYou(projectId);
  const [members, setMembers] = useState<MemberEntry[]>([]);
  const controls = memberControls(role);

  // Fetched again whenever the project's items change (joins, roles, removals).
  useEffect(() => {
    if (!computer) return;
    let current = true;
    void api.listMembers(projectId).then(
      (list) => current && setMembers(list),
      () => {},
    );
    return () => {
      current = false;
    };
  }, [projectId, computer, project]);

  if (!computer) {
    return (
      <div className="flex flex-col items-start gap-3 p-4 text-sm text-muted-foreground">
        <p>Only you are in {name}.</p>
        <Button size="sm" variant="outline" onClick={() => openMultiplayerDialog({ kind: "share", projectId })}>
          Share…
        </Button>
      </div>
    );
  }

  const setRole = (member: string, next: Role) =>
    void api.setRole(projectId, member, next).catch((err) => toast.error("Couldn't change the role", { description: String(err) }));
  const revoke = (invite: string) => void api.revokeInvite(invite).catch((err) => toast.error("Couldn't revoke it", { description: String(err) }));

  return (
    <div className="flex h-full flex-col gap-4 overflow-y-auto p-4 text-sm">
      <div className="flex items-center gap-2">
        <span className="mr-auto font-medium">{name}</span>
        {controls.invite && (
          <Button size="xs" variant="outline" onClick={() => openMultiplayerDialog({ kind: "share", projectId })}>
            Invite…
          </Button>
        )}
      </div>
      <ul className="flex flex-col gap-1">
        {members.map((member) => {
          const isYou = you ? member.id === you : member.role === "owner";
          const manage = !isYou && canManage(role, member);
          return (
            <li key={member.id} className="flex items-center gap-2.5 py-1">
              <span className={cn("size-1.5 shrink-0 rounded-full", member.online || isYou ? "bg-status-done" : "border border-muted-foreground")} />
              <PersonAvatar name={member.label} color={member.color} />
              <span className="min-w-0 truncate" title={member.name !== member.label ? member.name : undefined}>
                {member.label}
                {isYou && <span className="text-muted-foreground"> (you)</span>}
              </span>
              <span className="ml-auto flex items-center gap-2 text-muted-foreground">
                {manage ? (
                  <Choice label="Role" value={member.role} options={controls.assignable.map((r) => ({ value: r, label: ROLE_LABEL[r] }))} onChange={(r) => setRole(member.id, r)} />
                ) : (
                  ROLE_LABEL[member.role]
                )}
                {manage && (
                  <Button size="xs" variant="ghost" onClick={() => openMultiplayerDialog({ kind: "remove", projectId, member })}>
                    Remove
                  </Button>
                )}
              </span>
            </li>
          );
        })}
      </ul>
      {controls.invite && project && project.invites.length > 0 && (
        <div className="flex flex-col gap-1">
          <span className="text-xs font-medium text-muted-foreground">Invites</span>
          {project.invites.map((invite) => (
            <div key={invite.id} className="flex items-center gap-3 py-1">
              <span className="min-w-0 truncate">{invite.label}</span>
              <span className="text-muted-foreground">{ROLE_LABEL[invite.role]}</span>
              <span className="text-muted-foreground">expires {new Date(invite.expires).toLocaleDateString([], { weekday: "short" })}</span>
              <Button size="xs" variant="ghost" className="ml-auto" onClick={() => revoke(invite.id)}>
                Revoke
              </Button>
            </div>
          ))}
        </div>
      )}
      {!computer.mine && (
        <Button size="xs" variant="ghost" className="self-start text-muted-foreground" onClick={() => openMultiplayerDialog({ kind: "leave", projectId })}>
          Leave {name}
        </Button>
      )}
    </div>
  );
}
