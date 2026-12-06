import { useEffect, useRef, useState } from "react";
import { useNow } from "@/hooks/use-now";
import type { ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { askedAgo, requestsFor, splitLabel } from "./join-requests";
import { RequestActions, RequestAvatar, RequestCode } from "./JoinRequest";
import { ROLE_LABEL } from "./people";
import type { WaitingPerson } from "./requests";
import { useRevealedRequest } from "./store";
import { useCurrentRequests, useRequestProjectName } from "./use-join-requests";

/** How long a request the panel was opened on stays marked. */
const REVEAL_MS = 2000;

/** Everyone waiting to be let in, at the top of the Multiplayer panel: this project's first (ux §5). */
export function WantsToJoin({ projectId }: { projectId: ProjectId }) {
  const requests = requestsFor(projectId, useCurrentRequests());
  const now = useNow(requests.length > 0, 30_000);
  if (requests.length === 0) return null;
  return (
    <section className="flex flex-col gap-1 border-b pb-3">
      <h3 className="flex items-center gap-2 text-xs font-medium text-muted-foreground">
        <span aria-hidden className="size-1.5 rounded-full bg-status-waiting" />
        Wants to join
        <span className="tabular-nums">{requests.length}</span>
      </h3>
      <ul className="flex flex-col">
        {requests.map((person) => (
          <RequestRow key={person.device} person={person} otherProject={person.projectId !== projectId} now={now} />
        ))}
      </ul>
    </section>
  );
}

function RequestRow({ person, otherProject, now }: { person: WaitingPerson; otherProject: boolean; now: number }) {
  const project = useRequestProjectName(person.projectId);
  const { name, device } = splitLabel(person.label);
  const details = [device, otherProject ? project : null, askedAgo(person.since, now)].filter(Boolean).join(" · ");
  const marked = useRevealed(person);
  const ref = useRef<HTMLLIElement>(null);
  useEffect(() => {
    if (marked) ref.current?.scrollIntoView({ block: "nearest" });
  }, [marked]);

  return (
    <li ref={ref} className={cn("-mx-2 flex flex-col gap-2 rounded-md px-2 py-2 transition-colors duration-700", marked && "bg-accent")}>
      <div className="flex items-center gap-2.5">
        <RequestAvatar person={person} size="md" />
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="truncate">
            {name}
            <span className="text-muted-foreground"> · {ROLE_LABEL[person.role]}</span>
          </span>
          <span className="truncate text-xs text-muted-foreground">{details}</span>
        </div>
      </div>
      <div className="flex items-center justify-between gap-3 pl-[34px]">
        <RequestCode code={person.code} className="text-xl" />
        <RequestActions person={person} size="xs" />
      </div>
    </li>
  );
}

/** Whether the panel was just opened on this request (from its notification): marked for a moment. */
function useRevealed(person: WaitingPerson): boolean {
  const revealed = useRevealedRequest((s) => s.device === person.device);
  const [marked, setMarked] = useState(false);
  useEffect(() => {
    if (!revealed) return;
    useRevealedRequest.setState({ device: null });
    setMarked(true);
  }, [revealed]);
  useEffect(() => {
    if (!marked) return;
    const timer = setTimeout(() => setMarked(false), REVEAL_MS);
    return () => clearTimeout(timer);
  }, [marked]);
  return marked;
}
