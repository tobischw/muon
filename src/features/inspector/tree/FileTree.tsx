import { ChevronRight, Folder, FolderOpen } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import type { AgentId, ChangedFile } from "@/lib/protocol";
import { useLoad } from "@/hooks/use-load";
import { useFileIndex } from "@/store/file-index";
import { useFocus } from "@/store/focus";
import { cn } from "@/lib/utils";
import { startPanelDrag } from "@/features/workspace/drag";
import { openFile } from "@/features/workspace/open";
import { useActivePath } from "@/features/workspace/tabs-store";
import { fileMenu } from "../file-menu";
import { PanelMessage } from "../PanelMessage";
import { ancestors, buildTree, filterPaths, visibleRows, type TreeRow } from "./build-tree";
import { fileIcon } from "./file-icons";

const INDENT = 12;
const STATUS: Record<ChangedFile["status"], { mark: string; className: string }> = {
  added: { mark: "A", className: "text-status-done" },
  modified: { mark: "M", className: "text-status-waiting" },
  deleted: { mark: "D", className: "text-status-failed" },
  renamed: { mark: "R", className: "text-status-waiting" },
};

/** The thread's worktree as a tree. Click previews, double-click keeps open, drag into the dock to place. */
export function FileTree({ threadId, version }: { threadId: AgentId; version: number }) {
  const entry = useFileIndex((s) => s.byThread[threadId]);
  const error = useFileIndex((s) => s.errors[threadId]);
  const ensure = useFileIndex((s) => s.ensure);
  const changes = useLoad(`${threadId}:${version}`, () => api.listChanges(threadId));
  const activePath = useActivePath();
  const [query, setQuery] = useState("");
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  const [cursor, setCursor] = useState<string | null>(null);

  useEffect(() => ensure(threadId, version), [threadId, version, ensure]);

  // Reveal the focused file.
  useEffect(() => {
    if (!activePath) return;
    setExpanded((prev) => new Set([...prev, ...ancestors(activePath)]));
    setCursor(activePath);
  }, [activePath]);

  const status = useMemo(
    () => new Map((changes.status === "ready" ? changes.data : []).map((c) => [c.path, STATUS[c.status]])),
    [changes],
  );
  const filtering = query.trim() !== "";
  const rows = useMemo(() => {
    const paths = filterPaths(entry?.files ?? [], query);
    const tree = buildTree(paths);
    // While filtering, every folder holding a match is open.
    const open = filtering ? new Set(paths.flatMap(ancestors)) : expanded;
    return visibleRows(tree, open);
  }, [entry, query, filtering, expanded]);

  const toggle = (path: string, open?: boolean) =>
    setExpanded((prev) => {
      const next = new Set(prev);
      if (open ?? !next.has(path)) next.add(path);
      else next.delete(path);
      return next;
    });

  const activate = (row: TreeRow, keep: boolean) => {
    setCursor(row.node.path);
    if (row.node.children) toggle(row.node.path);
    else openFile(row.node.path, { keep });
  };

  const onKeyDown = useTreeKeys({ rows, cursor, setCursor, toggle, expanded: filtering ? null : expanded, activate });

  if (!entry) return <PanelMessage>{error ?? "Loading…"}</PanelMessage>;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <FilterBox value={query} onChange={setQuery} />
      <div role="tree" tabIndex={0} onKeyDown={onKeyDown} className="min-h-0 flex-1 overflow-y-auto pb-2 outline-none">
        {rows.map((row) => (
          <Row
            key={row.node.path}
            row={row}
            threadId={threadId}
            expanded={filtering || expanded.has(row.node.path)}
            cursor={row.node.path === cursor}
            active={row.node.path === activePath}
            status={status.get(row.node.path) ?? (row.node.children ? folderStatus(row.node.path, status) : undefined)}
            onClick={() => activate(row, false)}
            onDoubleClick={() => !row.node.children && activate(row, true)}
          />
        ))}
      </div>
    </div>
  );
}

interface RowProps {
  row: TreeRow;
  threadId: AgentId;
  expanded: boolean;
  cursor: boolean;
  active: boolean;
  status: { mark: string; className: string } | undefined;
  onClick: () => void;
  onDoubleClick: () => void;
}

function Row({ row, threadId, expanded, cursor, active, status, onClick, onDoubleClick }: RowProps) {
  const ref = useRef<HTMLDivElement>(null);
  const { node, depth } = row;
  const isFolder = Boolean(node.children);
  const Icon = isFolder ? (expanded ? FolderOpen : Folder) : fileIcon(node.name);

  useEffect(() => {
    if (cursor) ref.current?.scrollIntoView({ block: "nearest" });
  }, [cursor]);

  const menu = () =>
    fileMenu({
      agentId: threadId,
      path: node.path,
      folder: isFolder,
      changed: status !== undefined,
      deleted: status === STATUS.deleted,
    });

  return (
    <ContextMenuFor items={menu}>
      <div
        ref={ref}
        role="treeitem"
        aria-expanded={isFolder ? expanded : undefined}
        aria-selected={active}
        draggable={!isFolder}
        onDragStart={(e) => startPanelDrag(e, { kind: "file", agentId: threadId, path: node.path })}
        onClick={onClick}
        onDoubleClick={onDoubleClick}
        className={cn(
          "relative flex h-[26px] cursor-default items-center gap-1.5 pr-3 text-[13px]",
          active ? "bg-accent" : "hover:bg-accent/50 data-[state=open]:bg-accent/50",
          cursor && "ring-1 ring-ring ring-inset",
        )}
        style={{ paddingLeft: 8 + depth * INDENT }}
      >
        <IndentGuides depth={depth} />
        <ChevronRight
          className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", !isFolder && "invisible", expanded && "rotate-90")}
        />
        <Icon className="size-4 shrink-0 text-muted-foreground" />
        <span className={cn("truncate", status?.className)}>{node.name}</span>
        {status && <span className={cn("ml-auto shrink-0 font-mono text-[11px]", status.className)}>{status.mark}</span>}
      </div>
    </ContextMenuFor>
  );
}

function IndentGuides({ depth }: { depth: number }) {
  return (
    <>
      {Array.from({ length: depth }, (_, i) => (
        <span key={i} aria-hidden className="absolute inset-y-0 border-l border-border/70" style={{ left: 15 + i * INDENT }} />
      ))}
    </>
  );
}

function FilterBox({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const request = useFocus((s) => (s.input?.target === "fileFilter" ? s.input.n : 0));
  useEffect(() => {
    if (request) ref.current?.focus();
  }, [request]);

  return (
    <div className="p-2">
      <Input
        ref={ref}
        id="file-tree-filter"
        placeholder="Filter files  ⌘P"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && onChange("")}
        className="h-8"
      />
    </div>
  );
}

/** A folder shows the strongest status among the changed files inside it. */
function folderStatus(folder: string, status: Map<string, { mark: string; className: string }>) {
  const prefix = `${folder}/`;
  for (const [path, s] of status) if (path.startsWith(prefix)) return { mark: "•", className: s.className };
  return undefined;
}

interface TreeKeyOptions {
  rows: TreeRow[];
  cursor: string | null;
  setCursor: (path: string) => void;
  toggle: (path: string, open?: boolean) => void;
  /** Null while filtering, when folders can't be collapsed. */
  expanded: ReadonlySet<string> | null;
  activate: (row: TreeRow, keep: boolean) => void;
}

/** ↑↓ move, → opens a folder or steps in, ← closes it or steps out, Enter opens. */
function useTreeKeys({ rows, cursor, setCursor, toggle, expanded, activate }: TreeKeyOptions) {
  return (e: KeyboardEvent) => {
    const index = Math.max(0, rows.findIndex((r) => r.node.path === cursor));
    const row = rows[index];
    if (!row) return;
    const isOpen = expanded === null || expanded.has(row.node.path);
    const handlers: Record<string, () => void> = {
      ArrowDown: () => setCursor(rows[Math.min(index + 1, rows.length - 1)].node.path),
      ArrowUp: () => setCursor(rows[Math.max(index - 1, 0)].node.path),
      ArrowRight: () => {
        if (!row.node.children) return;
        if (!isOpen) toggle(row.node.path, true);
        else if (rows[index + 1]?.depth > row.depth) setCursor(rows[index + 1].node.path);
      },
      ArrowLeft: () => {
        if (row.node.children && isOpen && expanded !== null) toggle(row.node.path, false);
        else {
          const parent = ancestors(row.node.path).at(-1);
          if (parent) setCursor(parent);
        }
      },
      Enter: () => activate(row, true),
    };
    const handler = handlers[e.key];
    if (handler) {
      e.preventDefault();
      handler();
    }
  };
}
