import { ArrowDown, ArrowUp, Copy, Search, X } from "lucide-react";
import { useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { toast } from "sonner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { ProcessId, ProcessInfo } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { sendInput } from "./actions";
import { PortLinks } from "./PortLinks";
import { ProcessGlyph } from "./ProcessGlyph";
import { isRunning, statusText } from "./processes";
import { Runtime } from "./Runtime";
import { StopButton } from "./StopButton";
import type { TerminalHandle } from "./terminal/Terminal";
import { TerminalView } from "./terminal/TerminalView";
import { useProcessFeed } from "./use-process-feed";

/** One process's output as a terminal, following it live, with its command, status and controls above. */
export function ProcessView({ processId }: { processId: ProcessId }) {
  const process = useAgents((s) => s.processes[processId]);
  const [terminal, setTerminal] = useState<TerminalHandle | null>(null);
  const [searching, setSearching] = useState(false);
  useProcessFeed(processId, terminal);
  if (!process) return <PanelMessage>This process is no longer around.</PanelMessage>;

  const onKeyDownCapture = (e: KeyboardEvent) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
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
        <TerminalView ref={setTerminal} />
      </div>
      {process.background && isRunning(process) && <InputLine processId={process.id} />}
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

/** A line of stdin for a running background process; Enter sends it with a newline. */
function InputLine({ processId }: { processId: ProcessId }) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <form
      className="border-t px-3 py-1"
      onSubmit={(e) => {
        e.preventDefault();
        const field = input.current;
        if (!field) return;
        sendInput(processId, field.value);
        field.value = "";
      }}
    >
      <input
        ref={input}
        placeholder="stdin"
        aria-label="Send input to the process"
        className="w-full bg-transparent py-0.5 font-mono text-xs outline-none placeholder:text-muted-foreground/60"
      />
    </form>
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
