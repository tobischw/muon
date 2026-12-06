import { HoverCard } from "radix-ui";
import { Button } from "@/components/ui/button";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { startFollowing, stopFollowing, useFollow } from "./follow-store";
import { ROLE_LABEL } from "./people";
import { PersonAvatar } from "./PersonAvatar";
import { avatarRow, viewingLine, type PersonShown } from "./presence";
import { useSpots } from "./presence-store";
import { spotOf } from "./transcript-spots";
import { usePictureOf } from "./use-picture";
import { useLookingAt } from "./use-presence";

/** Who's looking at a thread, on its sidebar row: up to three small avatars, then `+2` (ux §6). */
export function ThreadRowPresence({ projectId, threadId, className }: { projectId: ProjectId; threadId: AgentId; className?: string }) {
  const looking = useLookingAt(projectId, threadId);
  const pictureOf = usePictureOf(projectId);
  if (looking.length === 0) return null;
  const { shown, more } = avatarRow(looking);
  return (
    <span className={cn("flex shrink-0 items-center", className)}>
      <span className="flex -space-x-1">
        {shown.map(({ member }) => (
          <PersonAvatar key={member.id} name={member.label} color={member.color} picture={pictureOf(member)} className="ring-1 ring-background" />
        ))}
      </span>
      {more > 0 && <span className="pl-1 text-[11px] text-muted-foreground tabular-nums">+{more}</span>}
    </span>
  );
}

/** Who's looking at a thread, beside its computer: larger avatars, each with a card saying what they're viewing. */
export function ThreadHeaderPresence({ projectId, threadId }: { projectId: ProjectId; threadId: AgentId }) {
  const looking = useLookingAt(projectId, threadId);
  const pictureOf = usePictureOf(projectId);
  if (looking.length === 0) return null;
  const { shown, more } = avatarRow(looking);
  return (
    <span className="flex shrink-0 items-center gap-1">
      {shown.map((shown) => (
        <PersonHoverCard key={shown.member.id} shown={shown} picture={pictureOf(shown.member)} />
      ))}
      {more > 0 && <span className="text-xs text-muted-foreground tabular-nums">+{more}</span>}
    </span>
  );
}

function PersonHoverCard({ shown: { person, member }, picture }: { shown: PersonShown; picture: string | null }) {
  const thread = person.view?.thread;
  const title = useAgents((s) => (thread ? s.agents[thread]?.info.title : undefined));
  const viewing = viewingLine(person.view, () => title);
  return (
    <HoverCard.Root openDelay={200} closeDelay={100}>
      <HoverCard.Trigger asChild>
        <span>
          <PersonAvatar name={member.label} color={member.color} picture={picture} size="md" />
        </span>
      </HoverCard.Trigger>
      <HoverCard.Portal>
        <HoverCard.Content
          side="top"
          sideOffset={6}
          collisionPadding={12}
          className="z-50 flex w-64 items-center gap-2.5 rounded-lg border bg-popover p-3 text-sm text-popover-foreground shadow-md outline-none"
        >
          <PersonAvatar name={member.label} color={member.color} picture={picture} size="md" />
          <span className="min-w-0 flex-1">
            <span className="block truncate font-medium">{member.label}</span>
            <span className="block truncate text-xs text-muted-foreground">
              {ROLE_LABEL[member.role]} · {viewing}
            </span>
          </span>
          <FollowButton person={person} member={member} />
        </HoverCard.Content>
      </HoverCard.Portal>
    </HoverCard.Root>
  );
}

/** Follow them: your transcript goes where theirs is until you scroll or press Esc. */
function FollowButton({ person, member }: PersonShown) {
  const following = useFollow((s) => s.following?.target.runner === person.runner && s.following.target.member === member.id);
  const toggle = () => {
    if (following) stopFollowing();
    else startFollowing({ runner: person.runner, member: member.id, label: member.label }, spotOf(useSpots.getState(), person.runner, member.id));
  };
  return (
    <Button size="xs" variant="ghost" onClick={toggle} className="shrink-0">
      {following ? "Stop" : "Follow"}
    </Button>
  );
}
