import { BookOpen, Bot, FilePen, FilePlus, FileText, FolderSearch, ListChecks, Search, SquareTerminal, Wrench, type LucideIcon } from "lucide-react";

const ICONS: Record<string, LucideIcon> = {
  read_file: FileText,
  write_file: FilePlus,
  edit_file: FilePen,
  glob: FolderSearch,
  grep: Search,
  bash: SquareTerminal,
  task: Bot,
  skill: BookOpen,
  tasks: ListChecks,
};

export function toolIcon(name: string): LucideIcon {
  return ICONS[name] ?? Wrench;
}
