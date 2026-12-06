import { CaseSensitive, Regex } from "lucide-react";
import { useMemo, useRef, useState } from "react";
import { Highlighted } from "@/components/search/Highlighted";
import { focusFirstRow, stepRowFocus } from "@/components/search/list-focus";
import { SearchField, SearchFieldButton } from "@/components/search/SearchField";
import { api } from "@/lib/api";
import type { AgentId, SearchHit, SearchOptions } from "@/lib/protocol";
import { useDebounced } from "@/hooks/use-debounced";
import { useLoad } from "@/hooks/use-load";
import { useFocus } from "@/store/focus";
import { useUi } from "@/store/ui";
import { hitPreview, matchTarget, toRegExp } from "./match";

const HIT = "[data-search-hit]";

/** Project-wide content search (⌘⇧F). Click a hit to open the file at that line. */
export function CodeSearch({ agentId }: { agentId: AgentId }) {
  const [query, setQuery] = useState("");
  const [options, setOptions] = useState<SearchOptions>({ regex: false, caseSensitive: false });
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const focusRequest = useFocus((s) => (s.input?.target === "codeSearch" ? s.input.n : 0));
  const debounced = useDebounced(query.trim(), 250);
  const key = debounced ? `${agentId}:${debounced}:${options.regex}:${options.caseSensitive}` : null;
  const hits = useLoad(key, () => api.searchCode(agentId, debounced, options));
  const groups = useMemo(() => (hits.status === "ready" ? groupByFile(hits.data) : []), [hits]);
  const invalid = options.regex && debounced !== "" && toRegExp(debounced, options) === null;

  return (
    <div className="flex min-h-0 flex-col">
      <div className="p-2">
        <SearchField
          value={query}
          onChange={setQuery}
          label="Search code"
          placeholder="Search code"
          shortcut="⌘⇧F"
          inputRef={inputRef}
          focusRequest={focusRequest}
          onArrowDown={() => focusFirstRow(listRef.current, HIT)}
          invalid={invalid}
          count={key && hits.status === "ready" ? hits.data.length : null}
          trailing={
            <>
              <SearchFieldButton label="Match case" pressed={options.caseSensitive} onClick={() => setOptions({ ...options, caseSensitive: !options.caseSensitive })}>
                <CaseSensitive className="size-4" />
              </SearchFieldButton>
              <SearchFieldButton label="Regular expression" pressed={options.regex} onClick={() => setOptions({ ...options, regex: !options.regex })}>
                <Regex className="size-3.5" />
              </SearchFieldButton>
            </>
          }
        />
      </div>
      <div ref={listRef} onKeyDown={(e) => stepRowFocus(e, HIT, () => inputRef.current?.focus())} className="min-h-0 overflow-y-auto pb-1">
        {key && hits.status === "error" && <p className="px-3 text-sm text-status-failed">{hits.error}</p>}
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
        const preview = hitPreview(hit.text, target);
        return (
          <button
            key={hit.line}
            type="button"
            data-search-hit=""
            onClick={() => openFile(path, { target })}
            onDoubleClick={() => openFile(path, { keep: true, target })}
            className="flex w-full gap-3 px-3 py-0.5 text-left font-mono text-[12px] outline-none hover:bg-accent/60 focus-visible:bg-accent"
          >
            <span className="w-8 shrink-0 text-right text-muted-foreground tabular-nums">{hit.line}</span>
            <span className="truncate whitespace-pre">
              <Highlighted text={preview.text} ranges={preview.ranges} />
            </span>
          </button>
        );
      })}
    </section>
  );
}

function groupByFile(hits: SearchHit[]): [string, SearchHit[]][] {
  const groups = new Map<string, SearchHit[]>();
  for (const hit of hits) groups.set(hit.path, [...(groups.get(hit.path) ?? []), hit]);
  return [...groups];
}
