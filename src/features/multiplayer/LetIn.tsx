import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { SECTION_HEADER } from "@/features/agents/section";
import { useNow } from "@/hooks/use-now";
import type { ProjectId } from "@/lib/protocol";
import { ROLE_LABEL } from "./people";
import { currentWaiting, type WaitingPerson } from "./requests";
import { admit, deny, useRequests } from "./store";
import { useMultiplayerEnabled } from "./use-people";

/** People waiting to join a project, above the threads that need you (ux §5). */
export function LetIn({ projectId }: { projectId: ProjectId | null }) {
  const enabled = useMultiplayerEnabled();
  const waiting = useRequests((s) => s.waiting);
  // Entries lapse after 15 minutes; a coarse clock is enough to drop them.
  const now = useNow(waiting.length > 0, 30_000);
  const here = currentWaiting({ waiting, offers: [] }, now).filter((w) => w.projectId === projectId);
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
  const act = (run: () => Promise<void>, what: string) => void run().catch((err) => toast.error(`Couldn't ${what}`, { description: String(err) }));
  return (
    <div className="flex flex-col gap-1.5 rounded-md px-2 py-1.5 text-sm">
      <span>
        {person.label} wants to join as {ROLE_LABEL[person.role]}
      </span>
      <span className="flex items-center gap-2 text-muted-foreground">
        code <span className="font-mono text-foreground tabular-nums">{person.code}</span>
        <span className="ml-auto flex gap-1">
          <Button size="xs" title={`Only if ${person.label} reads you the same code.`} onClick={() => act(() => admit(person.device), "let them in")}>
            Let in
          </Button>
          <Button size="xs" variant="ghost" onClick={() => act(() => deny(person.device), "deny")}>
            Deny
          </Button>
        </span>
      </span>
    </div>
  );
}
