import { ArrowDown, ArrowUp, Copy, Search, X } from "lucide-react";
import { useEffect, useMemo, useState, type KeyboardEvent, type ReactNode } from "react";
import { toast } from "sonner";
import { SearchField, SearchFieldButton } from "@/components/search/SearchField";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { ProcessId, ProcessInfo } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { resizeTerminal, typeInto } from "./actions";
import { PortLinks } from "./PortLinks";
import { ProcessMark } from "./ProcessGlyph";
import { isRunning, processLabel, statusText } from "./processes";
import { Runtime } from "./Runtime";
import { StopButton } from "./StopButton";
import { ShareToggle } from "./terminal/ShareToggle";
import type { TerminalHandle } from "./terminal/Terminal";
import { TerminalView } from "./terminal/TerminalView";
import { useProcessFeed } from "./use-process-feed";

/**
 * One process's output as a terminal, following it live, with its command, status and controls
 * above. A running background process or shell runs on a terminal in the engine, so this one is
 * its keyboard too: what's typed goes straight to it, and it follows the view's size.
 */
export function ProcessView({ processId, autoFocus = false }: { processId: ProcessId; autoFocus?: boolean }) {
  const process = useAgents((s) => s.processes[processId]);
  const [terminal, setTerminal] = useState<TerminalHandle | null>(null);
  // Each ⌘F counts up, refocusing the find bar when it's already open; 0 is closed.
  const [findRequest, setFindRequest] = useState(0);
  const hasOutput = useProcessFeed(processId, terminal);
  const interactive = process !== undefined && process.background && isRunning(process);
  const type = useMemo(() => typeInto(processId), [processId]);
  useEffect(() => {
    if (autoFocus && interactive) terminal?.focus();
  }, [autoFocus, interactive, terminal]);
  if (!process) return <PanelMessage>This process is no longer around.</PanelMessage>;

  // ⌘F only: Ctrl+F belongs to the program (forward a character in a shell).
  const onKeyDownCapture = (e: KeyboardEvent) => {
    if (e.metaKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      e.stopPropagation();
      setFindRequest((n) => n + 1);
    }
  };

  return (
    <div className="flex h-full flex-col" onKeyDownCapture={onKeyDownCapture}>
      <Header process={process} terminal={terminal} onSearch={() => setFindRequest((n) => n + 1)} />
      {findRequest > 0 && terminal && <SearchBar terminal={terminal} focusRequest={findRequest} onClose={() => setFindRequest(0)} />}
      {/* The terminal selects its own text; the page's selection would paint over its rows. */}
      <div className="relative min-h-0 flex-1">
        {hasOutput === false && (
          <p className="pointer-events-none absolute inset-x-0 top-0 px-3 py-2 text-sm text-muted-foreground">
            {isRunning(process) ? "No output yet" : "It printed nothing"}
          </p>
        )}
        <TerminalView
          ref={setTerminal}
          // Output from a pipe has bare line feeds; a terminal's already has its carriage returns.
          convertEol={!process.background}
          onInput={interactive ? type : undefined}
          onResize={interactive ? (size) => resizeTerminal(processId, size) : undefined}
        />
      </div>
    </div>
  );
}

function Header({ process, terminal, onSearch }: { process: ProcessInfo; terminal: TerminalHandle | null; onSearch: () => void }) {
  const running = isRunning(process);
  const copyAll = () => {
    if (!terminal) return;
    navigator.clipboard.writeText(terminal.text()).then(
      () => toast.success("Copied"),
      (err: unknown) => toast.error("Couldn't copy", { description: String(err) }),
    );
  };
  return (
    <div className="flex items-center gap-2.5 border-b px-3 py-2">
      <ProcessMark process={process} />
      <div className="min-w-0 flex-1">
        <p className="truncate font-mono text-[13px]" title={process.command}>
          {process.terminal ? processLabel(process) : process.command}
        </p>
        <p className="truncate text-xs text-muted-foreground" title={process.cwd}>
          {statusText(process.status)} · <Runtime process={process} /> · {process.cwd}
        </p>
      </div>
      <PortLinks ports={running ? process.ports : []} />
      {process.terminal && running && <ShareToggle terminal={process} />}
      <IconButton label="Find (⌘F)" onClick={onSearch}>
        <Search className="size-3.5" />
      </IconButton>
      <IconButton label="Copy output" onClick={copyAll}>
        <Copy className="size-3.5" />
      </IconButton>
      {running && <StopButton processId={process.id} className="size-6" />}
    </div>
  );
}

interface SearchBarProps {
  terminal: TerminalHandle;
  focusRequest: number;
  onClose: () => void;
}

function SearchBar({ terminal, focusRequest, onClose }: SearchBarProps) {
  const [query, setQuery] = useState("");
  // Whether the last search found anything; null before there's a query.
  const [found, setFound] = useState<boolean | null>(null);
  const find = (text: string, direction: "next" | "previous") => {
    if (!text) {
      terminal.clearSearch();
      setFound(null);
    } else setFound(terminal.find(text, direction));
  };
  const close = () => {
    terminal.clearSearch();
    onClose();
  };
  return (
    <div className="border-b p-2">
      <SearchField
        value={query}
        onChange={(text) => {
          setQuery(text);
          find(text, "next");
        }}
        label="Find in output"
        placeholder="Find"
        focusRequest={focusRequest}
        onEnter={(direction) => find(query, direction)}
        onLeave={close}
        // The terminal only says whether there's a match, not how many.
        count={found === false ? 0 : null}
        trailing={
          <>
            <SearchFieldButton label="Previous (⇧Enter)" disabled={!query} onClick={() => find(query, "previous")}>
              <ArrowUp className="size-3.5" />
            </SearchFieldButton>
            <SearchFieldButton label="Next (Enter)" disabled={!query} onClick={() => find(query, "next")}>
              <ArrowDown className="size-3.5" />
            </SearchFieldButton>
            <SearchFieldButton label="Close" onClick={close}>
              <X className="size-3.5" />
            </SearchFieldButton>
          </>
        }
      />
    </div>
  );
}

function IconButton({ label, onClick, children }: { label: string; onClick: () => void; children: ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={label}
          onClick={onClick}
          className="grid size-6 shrink-0 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          {children}
        </button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}
