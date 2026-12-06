import { BookOpen, Bot, Building2, Users, FileDiff, FileText, FolderTree, GitBranch, GitCompare, Globe, ListTree, Package, Plus, Puzzle, Search, Sparkles, SquareTerminal, Terminal, type LucideIcon } from "lucide-react";
import type { PanelKind } from "./panels";

export const PANEL_ICONS: Record<PanelKind, LucideIcon> = {
  threads: ListTree,
  fileTree: FolderTree,
  newThread: Plus,
  agent: Bot,
  project: BookOpen,
  people: Users,
  team: Building2,
  changes: GitCompare,
  git: GitBranch,
  gitDiff: FileDiff,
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
