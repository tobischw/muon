import { X } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { pictureUrl } from "./avatar";
import { letInHint, requestHeadline, splitLabel } from "./join-requests";
import { PersonAvatar } from "./PersonAvatar";
import type { WaitingPerson } from "./requests";
import { admit, deny } from "./store";

/** The verification code, large and spaced, so it's easy to read back to each other. */
export function RequestCode({ code, className }: { code: string; className?: string }) {
  return (
    <span aria-label={`Code ${code}`} className={cn("font-mono tracking-[0.2em] tabular-nums", className)}>
      {code}
    </span>
  );
}

/** Let in and Deny; Let in says to compare the code first. */
export function RequestActions({ person, size = "sm" }: { person: WaitingPerson; size?: "xs" | "sm" }) {
  const act = (run: () => Promise<void>, what: string) => void run().catch((err) => toast.error(`Couldn't ${what}`, { description: String(err) }));
  return (
    <span className="flex gap-1.5">
      <Tooltip>
        <TooltipTrigger asChild>
          <Button size={size} onClick={() => act(() => admit(person.device), "let them in")}>
            Let in
          </Button>
        </TooltipTrigger>
        <TooltipContent>{letInHint(person)}</TooltipContent>
      </Tooltip>
      <Button size={size} variant="ghost" onClick={() => act(() => deny(person.device), "deny")}>
        Deny
      </Button>
    </span>
  );
}

/**
 * The person asking, by the initials of their name: they get a color, and their picture reaches
 * the host, once they're in. Another device of someone already in shows that person's picture.
 */
export function RequestAvatar({ person, size }: { person: WaitingPerson; size?: "sm" | "md" }) {
  const known = useAgents((s) => (person.member ? Object.values(s.shared).find((p) => p.members[person.member!])?.members[person.member] : undefined));
  return <PersonAvatar name={splitLabel(person.label).name} picture={pictureUrl(person.runner, known?.avatar)} size={size} title={person.label} />;
}

/** A request's toast: who wants in, the code to compare, and the answer. It closes once the request is handled anywhere. */
export function JoinRequestToast({ person, project, onDismiss }: { person: WaitingPerson; project: string | null; onDismiss: () => void }) {
  return (
    <div className="flex w-[356px] flex-col gap-3 rounded-lg border bg-popover p-4 text-popover-foreground shadow-lg">
      <div className="flex items-start gap-2.5">
        <RequestAvatar person={person} size="md" />
        <p className="min-w-0 flex-1 pt-0.5 text-sm font-medium">{requestHeadline(person, project)}</p>
        <button type="button" aria-label="Dismiss" onClick={onDismiss} className="-mt-1 -mr-1 rounded p-1 text-muted-foreground hover:text-foreground">
          <X className="size-3.5" />
        </button>
      </div>
      <div className="flex items-end justify-between gap-3 pl-[34px]">
        <RequestCode code={person.code} className="text-2xl" />
        <RequestActions person={person} />
      </div>
    </div>
  );
}
