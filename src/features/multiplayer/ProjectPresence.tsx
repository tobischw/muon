import { HoverCard } from "radix-ui";
import { useMemo } from "react";
import { Button } from "@/components/ui/button";
import { agentColor } from "@/features/agents/status";
import { openView } from "@/features/workspace/open";
import { useActiveProject } from "@/features/workspace/tabs-store";
import type { ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { openMultiplayerDialog } from "./dialogs";
import { goToPerson } from "./go-to-person";
import { requestsLabel } from "./join-requests";
import { memberControls, ROLE_LABEL, type Computer } from "./people";
import { PersonAvatar } from "./PersonAvatar";
import { devicesLine, presenceStack, whereaboutsLine, type StackPerson } from "./presence-stack";
import { SharingHere } from "./Here";
import { useRequestCount } from "./use-join-requests";
import { useComputer, useMultiplayerEnabled, useRole, useSharedProject, useYou } from "./use-people";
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
            <StackAvatar key={entry.member.id} entry={entry} projectId={projectId} />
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
    </div>
  );
}

/** One person: ringed in their color while they're in this project, faded otherwise. Click to go where they are. */
function StackAvatar({ entry, projectId }: { entry: StackPerson; projectId: ProjectId }) {
  const { member, person, where } = entry;
  const thread = person.view?.thread;
  const title = useAgents((s) => (thread ? s.agents[thread]?.info.title : undefined));
  const line = whereaboutsLine(entry, () => title);
  const devices = devicesLine(person);
  const here = where === "here";
  return (
    <HoverCard.Root openDelay={200} closeDelay={100}>
      <HoverCard.Trigger asChild>
        <button
          type="button"
          aria-label={`${member.label}: ${line}`}
          onClick={() => goToPerson(projectId, here ? person.view : null)}
          style={here ? { boxShadow: `0 0 0 2px var(--background), 0 0 0 3.5px ${agentColor(member.color)}` } : undefined}
          className={cn("relative rounded-full hover:z-10", here ? "z-[1]" : "opacity-50 ring-2 ring-background hover:opacity-100")}
        >
          <PersonAvatar name={member.label} color={member.color} size="md" title="" />
        </button>
      </HoverCard.Trigger>
      <HoverCard.Portal>
        <HoverCard.Content
          side="bottom"
          align="end"
          sideOffset={8}
          collisionPadding={12}
          className="z-50 flex w-64 items-center gap-2.5 rounded-lg border bg-popover p-3 text-sm text-popover-foreground shadow-md outline-none"
        >
          <PersonAvatar name={member.label} color={member.color} size="md" />
          <span className="min-w-0">
            <span className="block truncate font-medium">{member.label}</span>
            <span className="block truncate text-xs text-muted-foreground">{[ROLE_LABEL[member.role], devices].filter(Boolean).join(" · ")}</span>
            <span className="block truncate text-xs text-muted-foreground">{line}</span>
          </span>
        </HoverCard.Content>
      </HoverCard.Portal>
    </HoverCard.Root>
  );
}
