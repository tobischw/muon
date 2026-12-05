import { CaseSensitive, Regex } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import type { AgentId, SearchHit, SearchOptions } from "@/lib/protocol";
import { useDebounced } from "@/hooks/use-debounced";
import { useLoad } from "@/hooks/use-load";
import { useUi } from "@/store/ui";
import { cn } from "@/lib/utils";
import { matchTarget, toRegExp } from "./match";
import { useFocusRequest } from "./use-focus-request";

/** Project-wide content search (⌘⇧F). Click a hit to open the file at that line. */
export function CodeSearch({ agentId }: { agentId: AgentId }) {
  const [query, setQuery] = useState("");
  const [options, setOptions] = useState<SearchOptions>({ regex: false, caseSensitive: false });
  const inputRef = useFocusRequest("codeSearch");
  const debounced = useDebounced(query.trim(), 250);
  const key = debounced ? `${agentId}:${debounced}:${options.regex}:${options.caseSensitive}` : null;
  const hits = useLoad(key, () => api.searchCode(agentId, debounced, options));
  const groups = useMemo(() => (hits.status === "ready" ? groupByFile(hits.data) : []), [hits]);
  const invalid = options.regex && debounced !== "" && toRegExp(debounced, options) === null;

  return (
    <div className="flex min-h-0 flex-col">
      <div className="flex items-center gap-1 p-2">
        <Input
          ref={inputRef}
          id="code-search"
          placeholder="Search code  ⌘⇧F"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-invalid={invalid}
          className="h-8 font-mono text-[13px]"
        />
        <Toggle label="Match case" on={options.caseSensitive} onClick={() => setOptions({ ...options, caseSensitive: !options.caseSensitive })}>
          <CaseSensitive className="size-4" />
        </Toggle>
        <Toggle label="Regular expression" on={options.regex} onClick={() => setOptions({ ...options, regex: !options.regex })}>
          <Regex className="size-4" />
        </Toggle>
      </div>
      <div className="min-h-0 overflow-y-auto pb-1">
        {key && hits.status === "error" && <p className="px-3 text-sm text-status-failed">{hits.error}</p>}
        {key && hits.status === "ready" && (
          <p className="px-3 pb-1 text-xs text-muted-foreground">
            {hits.data.length} {hits.data.length === 1 ? "result" : "results"} in {groups.length} {groups.length === 1 ? "file" : "files"}
          </p>
        )}
        {key && groups.map(([path, fileHits]) => <FileHits key={path} path={path} hits={fileHits} query={debounced} options={options} />)}
      </div>
    </div>
  );
}

function FileHits({ path, hits, query, options }: { path: string; hits: SearchHit[]; query: string; options: SearchOptions }) {
  const openFile = useUi((s) => s.openFile);
  return (
    <section className="pb-1">
      <h3 className="truncate px-3 py-1 font-mono text-[12px] font-medium">{path}</h3>
      {hits.map((hit) => {
        const target = matchTarget(hit.text, hit.line, query, options);
        return (
          <button
            key={hit.line}
            type="button"
            onClick={() => openFile(path, { target })}
            onDoubleClick={() => openFile(path, { keep: true, target })}
            className="flex w-full gap-3 px-3 py-0.5 text-left font-mono text-[12px] hover:bg-accent/60"
          >
            <span className="w-8 shrink-0 text-right text-muted-foreground tabular-nums">{hit.line}</span>
            <Highlighted text={hit.text} target={target} />
          </button>
        );
      })}
    </section>
  );
}

function Highlighted({ text, target }: { text: string; target: { startColumn?: number; endColumn?: number } }) {
  const { startColumn: s, endColumn: e } = target;
  if (s === undefined || e === undefined) return <span className="truncate">{text.trim()}</span>;
  // Trim long leading indentation/context so the match stays visible.
  const from = Math.max(0, s - 1 - 24);
  return (
    <span className="truncate whitespace-pre">
      {from > 0 && "…"}
      {text.slice(from, s - 1).trimStart()}
      <mark className="rounded-sm bg-status-waiting/30 text-foreground">{text.slice(s - 1, e - 1)}</mark>
      {text.slice(e - 1)}
    </span>
  );
}

function Toggle({ label, on, onClick, children }: { label: string; on: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      aria-pressed={on}
      title={label}
      onClick={onClick}
      className={cn(
        "grid size-8 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground",
        on && "bg-accent text-foreground ring-1 ring-ring",
      )}
    >
      {children}
    </button>
  );
}

function groupByFile(hits: SearchHit[]): [string, SearchHit[]][] {
  const groups = new Map<string, SearchHit[]>();
  for (const hit of hits) groups.set(hit.path, [...(groups.get(hit.path) ?? []), hit]);
  return [...groups];
}
