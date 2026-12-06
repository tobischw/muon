import { ChevronDown } from "lucide-react";
import { HoverCard } from "radix-ui";
import { useMemo } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { openView } from "@/features/workspace/open";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { api } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { openMultiplayerDialog } from "./dialogs";
import { goToPerson } from "./go-to-person";
import { canStopSharing, personActions, type PersonActions } from "./host-controls";
import { requestsLabel } from "./join-requests";
import { memberControls, ROLE_LABEL, type Computer } from "./people";
import { PersonAvatar } from "./PersonAvatar";
import { devicesLine, presenceStack, whereaboutsLine, type StackPerson } from "./presence-stack";
import { SharingHere } from "./Here";
import { useRequestCount } from "./use-join-requests";
import { useComputer, useMultiplayerEnabled, useRole, useSharedProject, useYou } from "./use-people";
import { usePictureOf } from "./use-picture";
import { usePeopleHere } from "./use-presence";

/**
 * Who's in the active project while it's shared, in the title bar, as a shared doc shows it: the
 * people here as overlapping avatars, anyone waiting to join, and Share (ux §6). Without a shared
 * project open, only the quiet "2 here" for projects this Mac shares, and nothing alone.
 */
export function ProjectPresence() {
  const enabled = useMultiplayerEnabled();
  const projectId = useActiveProject();
  const computer = useComputer(projectId);
  if (!enabled) return null;
  if (!projectId || !computer) return <SharingHere />;
  return <PresenceBar projectId={projectId} computer={computer} />;
}

function PresenceBar({ projectId, computer }: { projectId: ProjectId; computer: Computer }) {
  const project = useSharedProject(projectId);
  const you = useYou(projectId);
  const role = useRole(projectId);
  const { people, now } = usePeopleHere();
  const joining = useRequestCount(projectId);
  const members = project?.members;
  const stack = useMemo(
    () => presenceStack({ people, members: members ?? {}, projectId, runner: computer.runner.id, you, now }),
    [people, members, projectId, computer.runner.id, you, now],
  );
  // Owners share; admins on someone else's computer invite. Everyone else sees who's here.
  const share = computer.mine ? "Share" : memberControls(role).invite ? "Invite" : null;

  return (
    <div className="flex shrink-0 items-center gap-2">
      {joining > 0 && (
        <button
          type="button"
          title={requestsLabel(joining)}
          onClick={() => openView({ kind: "people" })}
          className="grid h-5 min-w-5 place-items-center rounded-full bg-status-waiting px-1.5 text-[11px] font-medium text-background tabular-nums"
        >
          {joining}
        </button>
      )}
      {stack.shown.length > 0 && (
        <div className="flex items-center -space-x-1.5">
          {stack.shown.map((entry) => (
            // Everyone in the stack is connected, and it leaves you out.
            <StackAvatar key={entry.member.id} entry={entry} projectId={projectId} actions={personActions(role, entry.member, false, true)} />
          ))}
        </div>
      )}
      {stack.more > 0 && (
        <button
          type="button"
          title={`${stack.more} more`}
          onClick={() => openView({ kind: "people" })}
          className="h-6 rounded-md px-1 text-xs text-muted-foreground tabular-nums hover:bg-accent hover:text-foreground"
        >
          +{stack.more}
        </button>
      )}
      {share && (
        <Button size="xs" variant="outline" onClick={() => openMultiplayerDialog({ kind: "share", projectId })}>
          {share}
        </Button>
      )}
      {canStopSharing(computer) && <SharingMenu projectId={projectId} />}
    </div>
  );
}

/** Beside Share on the Mac that shares the project: what else the owner can do with the share. */
function SharingMenu({ projectId }: { projectId: ProjectId }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button size="icon-xs" variant="ghost" aria-label="Sharing" title="Sharing" className="-ml-1.5 text-muted-foreground">
          <ChevronDown />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem variant="destructive" onSelect={() => openMultiplayerDialog({ kind: "stopSharing", projectId })}>
          Stop sharing…
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/**
 * One person: solid while they're in this project, faded otherwise. A thin ring in the bar's own
 * color keeps overlapping avatars apart. Click to go where they are; the owner and admins can
 * disconnect or remove them from the hover card.
 */
function StackAvatar({ entry, projectId, actions }: { entry: StackPerson; projectId: ProjectId; actions: PersonActions }) {
  const { member, person, where } = entry;
  const thread = person.view?.thread;
  const title = useAgents((s) => (thread ? s.agents[thread]?.info.title : undefined));
  const line = whereaboutsLine(entry, () => title);
  const devices = devicesLine(person);
  const here = where === "here";
  const picture = usePictureOf(projectId)(member);
  return (
    <HoverCard.Root openDelay={200} closeDelay={100}>
      <HoverCard.Trigger asChild>
        <button
          type="button"
          aria-label={`${member.label}: ${line}`}
          onClick={() => goToPerson(projectId, here ? person.view : null)}
          className={cn("relative rounded-full ring-2 ring-background hover:z-10", here ? "z-[1]" : "opacity-50 hover:opacity-100")}
        >
          <PersonAvatar name={member.label} color={member.color} picture={picture} size="md" title="" />
        </button>
      </HoverCard.Trigger>
      <HoverCard.Portal>
        <HoverCard.Content
          side="bottom"
          align="end"
          sideOffset={8}
          collisionPadding={12}
          className="z-50 flex w-64 flex-col gap-2 rounded-lg border bg-popover p-3 text-sm text-popover-foreground shadow-md outline-none"
        >
          <span className="flex items-center gap-2.5">
            <PersonAvatar name={member.label} color={member.color} picture={picture} size="md" />
            <span className="min-w-0">
              <span className="block truncate font-medium">{member.label}</span>
              <span className="block truncate text-xs text-muted-foreground">{[ROLE_LABEL[member.role], devices].filter(Boolean).join(" · ")}</span>
              <span className="block truncate text-xs text-muted-foreground">{line}</span>
            </span>
          </span>
          {(actions.disconnect || actions.remove) && (
            <span className="-mx-1.5 -mb-1 flex justify-end gap-1">
              {actions.disconnect && (
                <Button
                  size="xs"
                  variant="ghost"
                  onClick={() =>
                    void api.disconnectMember(projectId, member.id).catch((err) => toast.error("Couldn't disconnect them", { description: String(err) }))
                  }
                >
                  Disconnect
                </Button>
              )}
              {actions.remove && (
                <Button size="xs" variant="ghost" onClick={() => openMultiplayerDialog({ kind: "remove", projectId, member })}>
                  Remove from project
                </Button>
              )}
            </span>
          )}
        </HoverCard.Content>
      </HoverCard.Portal>
    </HoverCard.Root>
  );
}
