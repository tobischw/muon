import { BookOpen, Bot, FileDiff, FileText, FolderTree, GitCompare, Globe, ListTree, Package, Plus, Puzzle, Search, Sparkles, SquareTerminal, Terminal, type LucideIcon } from "lucide-react";
import type { PanelKind } from "./panels";

export const PANEL_ICONS: Record<PanelKind, LucideIcon> = {
  threads: ListTree,
  fileTree: FolderTree,
  newThread: Plus,
  agent: Bot,
  project: BookOpen,
  changes: GitCompare,
  file: FileText,
  diff: FileDiff,
  search: Search,
  artifact: Sparkles,
  artifacts: Package,
  processes: Terminal,
  process: SquareTerminal,
  terminal: SquareTerminal,
  extension: Puzzle,
  browser: Globe,
};
