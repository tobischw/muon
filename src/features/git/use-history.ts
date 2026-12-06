// A branch's history, a page at a time.
import { useCallback, useEffect, useState } from "react";
import { api } from "@/lib/api";
import type { GitCommit, ProjectId } from "@/lib/protocol";

/** Commits per page: a screenful or two. */
export const HISTORY_PAGE = 50;

export interface History {
  commits: GitCommit[];
  /** Older commits follow. */
  more: boolean;
  loading: boolean;
  error: string | null;
  loadMore: () => void;
}

/** `rev`'s commits, newest first: the first page at once, the next on `loadMore`. */
export function useHistory(projectId: ProjectId, rev: string): History {
  const [commits, setCommits] = useState<GitCommit[]>([]);
  const [more, setMore] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(
    (skip: number, isCurrent: () => boolean = () => true) => {
      setLoading(true);
      api.gitLog(projectId, rev, skip, HISTORY_PAGE).then(
        (page) => {
          if (!isCurrent()) return;
          setCommits((prev) => (skip === 0 ? page.commits : [...prev, ...page.commits]));
          setMore(page.more);
          setLoading(false);
        },
        (err: unknown) => {
          if (!isCurrent()) return;
          setError(String(err));
          setLoading(false);
        },
      );
    },
    [projectId, rev],
  );

  useEffect(() => {
    let current = true;
    load(0, () => current);
    return () => {
      current = false;
    };
  }, [load]);

  return { commits, more, loading, error, loadMore: () => load(commits.length) };
}
