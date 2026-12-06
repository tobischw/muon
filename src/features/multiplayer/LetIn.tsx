import { SECTION_HEADER } from "@/features/agents/section";
import type { ProjectId } from "@/lib/protocol";
import { splitLabel } from "./join-requests";
import { RequestActions, RequestAvatar, RequestCode } from "./JoinRequest";
import { ROLE_LABEL } from "./people";
import type { WaitingPerson } from "./requests";
import { useCurrentRequests } from "./use-join-requests";
import { useMultiplayerEnabled } from "./use-people";

/** People waiting to join a project, above the threads that need you (ux §5). */
export function LetIn({ projectId }: { projectId: ProjectId | null }) {
  const enabled = useMultiplayerEnabled();
  const here = useCurrentRequests().filter((w) => w.projectId === projectId);
  if (!enabled || here.length === 0) return null;
  return (
    <section className="mx-2 mb-2 flex flex-col gap-1 border-b pb-2">
      <h2 className={SECTION_HEADER}>Wants to join</h2>
      {here.map((person) => (
        <WaitingRow key={person.device} person={person} />
      ))}
    </section>
  );
}

function WaitingRow({ person }: { person: WaitingPerson }) {
  const { name, device } = splitLabel(person.label);
  return (
    <div className="flex flex-col gap-1.5 px-2 py-1.5 text-sm">
      <div className="flex min-w-0 items-center gap-2">
        <RequestAvatar person={person} />
        <span className="min-w-0 truncate" title={person.label}>
          {name} wants to join as {ROLE_LABEL[person.role]}
          {device && <span className="text-muted-foreground"> · {device}</span>}
        </span>
      </div>
      <div className="flex items-center justify-between gap-2 pl-6">
        <RequestCode code={person.code} className="text-base" />
        <RequestActions person={person} size="xs" />
      </div>
    </div>
  );
}
