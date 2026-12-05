import { BookOpen, Bot, FilePen, FilePlus, FileText, FolderSearch, Globe, ListChecks, Search, SquareTerminal, Telescope, Wrench, type LucideIcon } from "lucide-react";

const ICONS: Record<string, LucideIcon> = {
  read_file: FileText,
  write_file: FilePlus,
  edit_file: FilePen,
  glob: FolderSearch,
  grep: Search,
  bash: SquareTerminal,
  task: Bot,
  scout: Telescope,
  skill: BookOpen,
  tasks: ListChecks,
  web_search: Globe,
  web_fetch: Globe,
};

export function toolIcon(name: string): LucideIcon {
  return ICONS[name] ?? Wrench;
}
