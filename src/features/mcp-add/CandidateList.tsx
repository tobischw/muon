import { Check } from "lucide-react";
import { cn } from "@/lib/utils";
import { ServerSummary } from "./ServerSummary";
import type { Candidate } from "./snippet";
import { isObject } from "./server";

interface CandidateListProps {
  candidates: Candidate[];
  picked: ReadonlySet<string>;
  onToggle: (name: string) => void;
}

/** Servers to pick from, each with what it runs; those that can't be added say why. */
export function CandidateList({ candidates, picked, onToggle }: CandidateListProps) {
  return (
    <ul className="flex max-h-72 min-h-0 flex-col gap-1 overflow-y-auto">
      {candidates.map((c) => {
        const on = picked.has(c.name);
        return (
          <li key={c.name}>
            <button
              type="button"
              disabled={!c.add}
              aria-pressed={on}
              onClick={() => onToggle(c.name)}
              className="flex w-full min-w-0 items-start gap-2.5 rounded-md px-2 py-1.5 text-left hover:bg-accent disabled:hover:bg-transparent"
            >
              <span className={cn("mt-0.5 grid size-4 shrink-0 place-items-center rounded border", on && "border-foreground bg-foreground text-background")}>
                {on && <Check className="size-3" strokeWidth={3} />}
              </span>
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="font-medium">{c.name}</span>
                {c.add && isObject(c.add.server) ? <ServerSummary entry={c.add.server} /> : <span className="text-sm text-muted-foreground">{c.problem}</span>}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}
