import { useRef, useState } from "react";
import { CloudDownload, GitBranch as BranchIcon } from "lucide-react";
import { toast } from "sonner";
import { SearchField } from "@/components/search/SearchField";
import { focusFirstRow } from "@/components/search/list-focus";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { useLoad } from "@/hooks/use-load";
import { api } from "@/lib/api";
import type { GitCheckout, ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { ThreadsMergeLine } from "@/features/merging/ThreadsMergeLine";
import { useAgents } from "@/store/agents-store";
import { useCheckoutVersion } from "@/store/disk-changes-store";
import { BranchList } from "./BranchList";
import { BranchView } from "./BranchView";
import { BRANCH_ROW, groupBranches } from "./branches";

/**
 * A project's branches: threads', local and remote ones, each against the default branch. Picking
 * one shows its history and how it compares. Only Fetch and Create branch change anything.
 */
export function Git({ projectId }: { projectId: ProjectId }) {
  const [version, setVersion] = useState(0);
  const reload = () => setVersion((v) => v + 1);
  // The checkout moves outside Muon too: commits, pulls, switched branches, threads merged.
  const moved = useCheckoutVersion(projectId);
  const load = useLoad(projectId, () => api.gitBranches(projectId), version + moved);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);

  if (load.status === "loading") return <PanelMessage>Loading…</PanelMessage>;
  if (load.status === "error") return <PanelMessage>{load.error}</PanelMessage>;
  const { branches, checkout } = load.data;
  const defaultBranch = load.data.defaultBranch ?? null;
  const branch = selected ? branches.find((b) => b.name === selected) : undefined;

  const header = (
    <>
      <div className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
        <CheckoutState checkout={checkout} />
        <FetchButton projectId={projectId} onFetched={reload} />
      </div>
      <ThreadsMergeLine projectId={projectId} onUpdated={reload} />
    </>
  );

  if (branch) {
    return (
      <div className="flex h-full min-h-0 flex-col">
        {header}
        <BranchView
          key={`${branch.name}:${branch.head.sha}`}
          projectId={projectId}
          branch={branch}
          branches={branches}
          defaultBranch={defaultBranch}
          onBack={() => setSelected(null)}
          onChanged={reload}
        />
      </div>
    );
  }

  const groups = groupBranches(branches, defaultBranch, query, (id) => useAgents.getState().agents[id]?.info.title);
  const shown = groups.reduce((n, g) => n + g.branches.length, 0);
  return (
    <div className="flex h-full min-h-0 flex-col">
      {header}
      <div className="px-2 pt-2 pb-1">
        <SearchField
          value={query}
          onChange={setQuery}
          label="Search branches"
          placeholder="Search branches"
          inputRef={field}
          onArrowDown={() => focusFirstRow(list.current, BRANCH_ROW)}
          count={query ? shown : null}
        />
      </div>
      <BranchList
        listRef={list}
        groups={groups}
        defaultBranch={defaultBranch}
        query={query}
        onSelect={setSelected}
        onAboveFirst={() => field.current?.focus()}
      />
    </div>
  );
}

/** Where the user's own checkout is, read-only: Muon never switches it. */
function CheckoutState({ checkout }: { checkout: GitCheckout }) {
  const where = checkout.branch ?? "a detached HEAD";
  const changes = checkout.changed === 0 ? "clean" : `${checkout.changed} uncommitted`;
  return (
    <span className="flex min-w-0 flex-1 items-center gap-1.5 text-sm" title={`Your checkout is on ${where}, ${changes}. Muon doesn't change it.`}>
      <BranchIcon className="size-3.5 shrink-0 text-muted-foreground" />
      <span className="truncate font-mono text-[12.5px]">{where}</span>
      <span className="shrink-0 text-xs text-muted-foreground">{changes}</span>
    </span>
  );
}

/** `git fetch` for the project, so remote branches are current. */
function FetchButton({ projectId, onFetched }: { projectId: ProjectId; onFetched: () => void }) {
  const [fetching, setFetching] = useState(false);
  const fetch = async () => {
    setFetching(true);
    try {
      await api.gitFetch(projectId);
      onFetched();
    } catch (err) {
      toast.error("Couldn't fetch", { description: String(err) });
    } finally {
      setFetching(false);
    }
  };
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label="Fetch"
          disabled={fetching}
          onClick={() => void fetch()}
          className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50"
        >
          <CloudDownload className={cn("size-4", fetching && "animate-pulse")} />
        </button>
      </TooltipTrigger>
      <TooltipContent>Fetch from the project's remotes</TooltipContent>
    </Tooltip>
  );
}
