import { ArrowDown, ArrowUp, Copy, Search, X } from "lucide-react";
import { useEffect, useMemo, useState, type KeyboardEvent, type ReactNode } from "react";
import { toast } from "sonner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { ProcessId, ProcessInfo } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { resizeTerminal, typeInto } from "./actions";
import { PortLinks } from "./PortLinks";
import { ProcessGlyph } from "./ProcessGlyph";
import { isRunning, statusText } from "./processes";
import { Runtime } from "./Runtime";
import { StopButton } from "./StopButton";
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
  const [searching, setSearching] = useState(false);
  useProcessFeed(processId, terminal);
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
      setSearching(true);
    }
  };

  return (
    <div className="flex h-full flex-col" onKeyDownCapture={onKeyDownCapture}>
      <Header process={process} terminal={terminal} onSearch={() => setSearching(true)} />
      {searching && terminal && <SearchBar terminal={terminal} onClose={() => setSearching(false)} />}
      <div className="selectable min-h-0 flex-1">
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
      <ProcessGlyph status={process.status} />
      <div className="min-w-0 flex-1">
        <p className="truncate font-mono text-[13px]" title={process.command}>
          {process.command}
        </p>
        <p className="truncate text-xs text-muted-foreground" title={process.cwd}>
          {statusText(process.status)} · <Runtime process={process} /> · {process.cwd}
        </p>
      </div>
      <PortLinks ports={running ? process.ports : []} />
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

function SearchBar({ terminal, onClose }: { terminal: TerminalHandle; onClose: () => void }) {
  const [query, setQuery] = useState("");
  const close = () => {
    terminal.clearSearch();
    onClose();
  };
  const find = (direction: "next" | "previous") => query && terminal.find(query, direction);
  return (
    <div className="flex items-center gap-1 border-b px-3 py-1">
      <Search className="size-3.5 shrink-0 text-muted-foreground" />
      <input
        autoFocus
        value={query}
        placeholder="Find"
        aria-label="Find in output"
        onChange={(e) => {
          setQuery(e.target.value);
          if (e.target.value) terminal.find(e.target.value, "next");
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") find(e.shiftKey ? "previous" : "next");
          if (e.key === "Escape") {
            e.stopPropagation();
            close();
          }
        }}
        className="min-w-0 flex-1 bg-transparent py-0.5 text-sm outline-none placeholder:text-muted-foreground"
      />
      <IconButton label="Previous" onClick={() => find("previous")}>
        <ArrowUp className="size-3.5" />
      </IconButton>
      <IconButton label="Next" onClick={() => find("next")}>
        <ArrowDown className="size-3.5" />
      </IconButton>
      <IconButton label="Close" onClick={close}>
        <X className="size-3.5" />
      </IconButton>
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
