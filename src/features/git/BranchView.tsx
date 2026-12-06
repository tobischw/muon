import { useState } from "react";
import { ChevronLeft, GitBranchPlus, MoreHorizontal } from "lucide-react";
import { RelativeTime } from "@/components/RelativeTime";
import { Segmented } from "@/components/Segmented";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { openAgent } from "@/features/workspace/open";
import { useLoad } from "@/hooks/use-load";
import { api } from "@/lib/api";
import type { GitBranch, GitCommit, ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { ChangedFiles } from "./ChangedFiles";
import { aheadBehindLabel, compareTargets, shortSha } from "./branches";
import { askCreateBranch, askNewThreadFrom } from "./dialogs";
import { useHistory } from "./use-history";

type Tab = "history" | "compare";
const TABS: Record<Tab, string> = { history: "History", compare: "Compare" };

interface BranchViewProps {
  projectId: ProjectId;
  branch: GitBranch;
  branches: GitBranch[];
  defaultBranch: string | null;
  onBack: () => void;
  /** A branch was made: the list should be read again. */
  onChanged: () => void;
}

/** One branch: its history, a commit's files, or how it compares with another branch. */
export function BranchView({ projectId, branch, branches, defaultBranch, onBack, onChanged }: BranchViewProps) {
  const [tab, setTab] = useState<Tab>("history");
  const [commit, setCommit] = useState<GitCommit | null>(null);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <BranchHeader projectId={projectId} branch={branch} defaultBranch={defaultBranch} onBack={onBack} onChanged={onChanged} />
      {commit ? (
        <CommitDetail projectId={projectId} commit={commit} onBack={() => setCommit(null)} />
      ) : (
        <>
          <div className="flex shrink-0 px-3 py-2">
            <Segmented options={TABS} value={tab} onChange={setTab} />
          </div>
          {tab === "history" ? (
            <History projectId={projectId} rev={branch.name} onOpen={setCommit} />
          ) : (
            <Compare projectId={projectId} branch={branch} targets={compareTargets(branches, branch.name, defaultBranch)} />
          )}
        </>
      )}
    </div>
  );
}

function BranchHeader({ projectId, branch, defaultBranch, onBack, onChanged }: Omit<BranchViewProps, "branches">) {
  const thread = useAgents((s) => (branch.threadId ? s.agents[branch.threadId] : undefined));
  const standing = aheadBehindLabel(branch, defaultBranch);
  const createBranch = async () => {
    if (thread && (await askCreateBranch(thread.info.id))) onChanged();
  };
  return (
    <div className="flex shrink-0 items-start gap-1 border-b px-1 py-2">
      <button
        type="button"
        aria-label="All branches"
        title="All branches"
        onClick={onBack}
        className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <ChevronLeft className="size-4" />
      </button>
      <div className="min-w-0 flex-1 py-1">
        {thread ? (
          <button
            type="button"
            onClick={() => openAgent(thread.info.id, { keep: true })}
            title="Open the thread"
            className="flex max-w-full items-center gap-2 text-left text-sm font-medium hover:underline"
          >
            <StatusGlyph status={thread.status} />
            <span className="truncate">{thread.info.title}</span>
          </button>
        ) : (
          <p className="truncate font-mono text-[12.5px] font-medium">{branch.name}</p>
        )}
        <p className="mt-0.5 flex min-w-0 gap-2 text-xs text-muted-foreground">
          {thread && <span className="truncate font-mono">{branch.name}</span>}
          {branch.upstream && <span className="truncate font-mono">→ {branch.upstream}</span>}
          {standing?.title && <span className="shrink-0">{standing.title}</span>}
        </p>
      </div>
      {thread && (
        <button
          type="button"
          aria-label="Create branch"
          title="Create branch…"
          onClick={() => void createBranch()}
          className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <GitBranchPlus className="size-4" />
        </button>
      )}
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label="More"
          className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <MoreHorizontal className="size-4" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {thread && <DropdownMenuItem onSelect={() => openAgent(thread.info.id, { keep: true })}>Open thread</DropdownMenuItem>}
          {thread && <DropdownMenuItem onSelect={() => void createBranch()}>Create branch…</DropdownMenuItem>}
          <DropdownMenuItem onSelect={() => askNewThreadFrom(projectId, branch.name)}>New thread from this branch…</DropdownMenuItem>
          <DropdownMenuItem onSelect={() => void navigator.clipboard.writeText(branch.name)}>Copy name</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}

/** The branch's commits, newest first, a page at a time. */
function History({ projectId, rev, onOpen }: { projectId: ProjectId; rev: string; onOpen: (commit: GitCommit) => void }) {
  const history = useHistory(projectId, rev);
  if (history.error) return <p className="px-3 py-2 text-sm text-muted-foreground">{history.error}</p>;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto pb-2">
      <ul>
        {history.commits.map((commit) => (
          <li key={commit.sha}>
            <button type="button" onClick={() => onOpen(commit)} className="flex w-full flex-col gap-0.5 px-3 py-1.5 text-left hover:bg-accent/60">
              <span className="w-full truncate text-sm">{commit.subject}</span>
              <CommitByline commit={commit} />
            </button>
          </li>
        ))}
      </ul>
      {history.loading ? (
        <p className="px-3 py-2 text-sm text-muted-foreground">Loading…</p>
      ) : (
        history.more && (
          <button type="button" onClick={history.loadMore} className="px-3 py-2 text-sm text-muted-foreground hover:text-foreground">
            Show older commits
          </button>
        )
      )}
    </div>
  );
}

function CommitByline({ commit }: { commit: GitCommit }) {
  return (
    <span className="flex w-full min-w-0 items-center gap-2 text-xs text-muted-foreground">
      <span className="min-w-0 truncate">{commit.author}</span>
      <RelativeTime at={commit.at} className="shrink-0" />
      <span className="ml-auto shrink-0 font-mono">{shortSha(commit.sha)}</span>
    </span>
  );
}

/** What one commit changed, against its first parent. */
function CommitDetail({ projectId, commit, onBack }: { projectId: ProjectId; commit: GitCommit; onBack: () => void }) {
  const load = useLoad(commit.sha, () => api.gitCommitFiles(projectId, commit.sha));
  return (
    <div className="min-h-0 flex-1 overflow-y-auto pb-2">
      <div className="flex items-start gap-1 px-1 py-2">
        <button
          type="button"
          aria-label="History"
          title="History"
          onClick={onBack}
          className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <ChevronLeft className="size-4" />
        </button>
        <div className="flex min-w-0 flex-1 flex-col gap-0.5 py-1 pr-2">
          <p className="text-sm font-medium">{commit.subject}</p>
          <CommitByline commit={commit} />
        </div>
      </div>
      {load.status === "loading" && <p className="px-3 py-2 text-sm text-muted-foreground">Loading…</p>}
      {load.status === "error" && <p className="px-3 py-2 text-sm text-muted-foreground">{load.error}</p>}
      {load.status === "ready" && (
        <ChangedFiles projectId={projectId} files={load.data.files} from={load.data.parent} to={commit.sha} label={shortSha(commit.sha)} />
      )}
    </div>
  );
}

/** The branch against another, as a pull request from it would show: commits each way and the files it changed. */
function Compare({ projectId, branch, targets }: { projectId: ProjectId; branch: GitBranch; targets: string[] }) {
  const [base, setBase] = useState(targets[0] ?? "");
  const load = useLoad(base ? `${base}...${branch.head.sha}` : null, () => api.gitCompare(projectId, base, branch.name));
  if (!base) return <p className="px-3 py-2 text-sm text-muted-foreground">There's no other branch to compare with.</p>;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto pb-2">
      <label className="flex items-center gap-2 px-3 pb-1 text-sm text-muted-foreground">
        Against
        <select
          value={base}
          onChange={(e) => setBase(e.target.value)}
          className="min-w-0 flex-1 truncate rounded-md border bg-transparent px-2 py-1 font-mono text-[12.5px] text-foreground"
        >
          {targets.map((name) => (
            <option key={name} value={name}>
              {name}
            </option>
          ))}
        </select>
      </label>
      {load.status === "loading" && <p className="px-3 py-2 text-sm text-muted-foreground">Loading…</p>}
      {load.status === "error" && <p className="px-3 py-2 text-sm text-muted-foreground">{load.error}</p>}
      {load.status === "ready" && (
        <>
          <p className="px-3 py-1 text-xs text-muted-foreground">
            {aheadBehindLabel(load.data, base)?.title}
            {load.data.mergeBase ? "" : ". They share no history."}
          </p>
          <ChangedFiles
            projectId={projectId}
            files={load.data.files}
            from={load.data.mergeBase ?? load.data.base}
            to={load.data.head}
            label={`${base}…${branch.name}`}
          />
        </>
      )}
    </div>
  );
}
