import { useEffect, useState } from "react";
import { toast } from "sonner";
import { useShallow } from "zustand/react/shallow";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import type { MemberEntry, ProjectId, Role } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { Choice } from "./Choice";
import { openMultiplayerDialog } from "./dialogs";
import { canStopSharing, personActions } from "./host-controls";
import { canManage, memberControls, ROLE_LABEL } from "./people";
import { PersonAvatar } from "./PersonAvatar";
import { memberDevices, memberStatus, statusLine, type MemberStatus } from "./presence";
import { usePeopleHere } from "./use-presence";
import { WantsToJoin } from "./WantsToJoin";
import { useComputer, useRole, useSharedProject, useYou } from "./use-people";
import { usePictureOf } from "./use-picture";

const STATUS_DOT: Record<MemberStatus, string> = {
  online: "bg-status-done",
  idle: "bg-muted-foreground",
  offline: "border border-muted-foreground",
};

/** Who's waiting to join, who's in a shared project, whether they're here now, their roles and the invites out (ux §5, §10). */
export function People({ projectId }: { projectId: ProjectId }) {
  const name = useWorkspace((s) => s.projects.find((p) => p.id === projectId)?.name ?? "");
  const computer = useComputer(projectId);
  const project = useSharedProject(projectId);
  const role = useRole(projectId);
  const you = useYou(projectId);
  const pictureOf = usePictureOf(projectId);
  const [members, setMembers] = useState<MemberEntry[]>([]);
  const controls = memberControls(role);
  const { people, now } = usePeopleHere();
  const here = people.filter((p) => p.runner === computer?.runner.id);
  const hereKey = here.map((p) => p.member).join(" ");
  // Only the titles of threads people are looking at: the panel stays put while agents stream.
  const titles = useAgents(useShallow((s) => Object.fromEntries(here.flatMap((p) => (p.view?.thread ? [[p.view.thread, s.agents[p.view.thread]?.info.title]] : [])))));
  const threadTitle = (id: string): string | undefined => titles[id];

  // Fetched again whenever the project's items change (joins, roles, removals) or someone comes or goes.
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
  }, [projectId, computer, project, hereKey]);

  if (!computer) {
    return (
      <div className="flex h-full flex-col gap-4 overflow-y-auto p-4 text-sm">
        <WantsToJoin projectId={projectId} />
        <div className="flex flex-col items-start gap-3 text-muted-foreground">
          <p>Only you are in {name}.</p>
          <Button size="sm" variant="outline" onClick={() => openMultiplayerDialog({ kind: "share", projectId })}>
            Share…
          </Button>
        </div>
      </div>
    );
  }

  const setRole = (member: string, next: Role) =>
    void api.setRole(projectId, member, next).catch((err) => toast.error("Couldn't change the role", { description: String(err) }));
  const revoke = (invite: string) => void api.revokeInvite(invite).catch((err) => toast.error("Couldn't revoke it", { description: String(err) }));
  const disconnect = (member: string) =>
    void api.disconnectMember(projectId, member).catch((err) => toast.error("Couldn't disconnect them", { description: String(err) }));

  return (
    <div className="flex h-full flex-col gap-4 overflow-y-auto p-4 text-sm">
      <WantsToJoin projectId={projectId} />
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
          const person = here.find((p) => p.member === member.id);
          const status = isYou ? "online" : memberStatus(person, member.online, now);
          const actions = personActions(role, member, isYou, status !== "offline");
          const devices = isYou ? [] : memberDevices(person?.devices ?? [], member.devices ?? []);
          return (
            <li key={member.id} className="flex flex-col gap-0.5 py-1">
              <div className="flex items-center gap-2.5">
                <span className={cn("size-1.5 shrink-0 rounded-full", STATUS_DOT[status])} />
                <PersonAvatar name={member.label} color={member.color} picture={pictureOf(member)} />
                <span className="min-w-0 truncate" title={member.name !== member.label ? member.name : undefined}>
                  {member.label}
                  {isYou && <span className="text-muted-foreground"> (you)</span>}
                </span>
                {!isYou && <span className="min-w-0 truncate text-muted-foreground">{statusLine(status, person?.view ?? null, projectId, threadTitle)}</span>}
                <span className="ml-auto flex shrink-0 items-center gap-2 text-muted-foreground">
                  {manage ? (
                    <Choice label="Role" value={member.role} options={controls.assignable.map((r) => ({ value: r, label: ROLE_LABEL[r] }))} onChange={(r) => setRole(member.id, r)} />
                  ) : (
                    ROLE_LABEL[member.role]
                  )}
                  {actions.disconnect && (
                    <Button size="xs" variant="ghost" onClick={() => disconnect(member.id)}>
                      Disconnect
                    </Button>
                  )}
                  {actions.remove && (
                    <Button size="xs" variant="ghost" onClick={() => openMultiplayerDialog({ kind: "remove", projectId, member })}>
                      Remove
                    </Button>
                  )}
                </span>
              </div>
              {/* Admins get every device; others see them only while more than one is here. */}
              {(devices.length > 1 || (member.devices?.length ?? 0) > 0) && (
                <ul className="flex flex-col pl-[34px] text-xs text-muted-foreground">
                  {devices.map(({ device, here }) => (
                    <li key={device} className="truncate font-mono">
                      {device.slice(0, 10)}
                      {here && <span className="font-sans"> · here</span>}
                    </li>
                  ))}
                </ul>
              )}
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
      {canStopSharing(computer) && (
        <Button size="xs" variant="ghost" className="self-start text-muted-foreground" onClick={() => openMultiplayerDialog({ kind: "stopSharing", projectId })}>
          Stop sharing…
        </Button>
      )}
    </div>
  );
}
