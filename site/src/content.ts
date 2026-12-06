// The page's own copy, kept out of the components so the sections stay layout only. What Muon is
// for (the headline and the pillars) is shared with onboarding, in src/features/brand/copy.ts.
import type { LucideIcon } from "lucide-react";
import {
  AppWindow,
  Bell,
  BookOpen,
  Camera,
  Command,
  CornerDownRight,
  Eye,
  FileDiff,
  FileText,
  History,
  ListChecks,
  MessageSquare,
  SlidersHorizontal,
  SquareTerminal,
  Workflow,
} from "lucide-react";

export const VERSION = __MUON_VERSION__;

/** Where the download buttons point: that version's disk image on its GitHub release. */
export const DOWNLOAD_URL = `https://github.com/tobischw/muon/releases/download/v${VERSION}/Muon_${VERSION}_aarch64.dmg`;

export interface Detail {
  icon: LucideIcon;
  title: string;
  body: string;
}

/** Why Muon has no editor: the idea right under the hero. */
export const NO_EDITOR: Detail[] = [
  {
    icon: Eye,
    title: "Read-only by design",
    body: "Files and diffs open read-only. Every change comes from an agent, so every change has its reason in a transcript.",
  },
  {
    icon: MessageSquare,
    title: "Talk to change code",
    body: "Describe what you want in a thread. Steer the agent while it works, or fork from any turn to try again.",
  },
  {
    icon: AppWindow,
    title: "Everything around the code",
    body: "Branches, checkpoints, terminals, previews and reviews are in one window, made for many agents at once.",
  },
];

export const DETAILS: Detail[] = [
  { icon: ListChecks, title: "Task lists", body: "Agents plan in a live task list you can watch and edit." },
  { icon: CornerDownRight, title: "Steer mid-run", body: "Send a message while an agent works. It reads it at the next step, or after the turn." },
  { icon: SlidersHorizontal, title: "Questions and widgets", body: "Agents ask multiple-choice questions and show forms, tables and live previews." },
  { icon: Camera, title: "Screenshots", body: "Agents screenshot what they build and look at it before calling it done." },
  { icon: FileDiff, title: "Changes and files", body: "Review diffs and browse the worktree in a read-only code view." },
  { icon: SquareTerminal, title: "Processes", body: "Dev servers and commands that agents start, with their live output." },
  { icon: BookOpen, title: "Project context", body: "A short document about your project, written once and given to every agent." },
  { icon: History, title: "Nothing lost on quit", body: "Threads reopen exactly as you left them, and interrupted turns pick up again." },
  { icon: FileText, title: "Claude Code setups", body: "CLAUDE.md, AGENTS.md and skills in .claude/skills work as they are." },
  { icon: Command, title: "Command palette", body: "Every panel and action is one ⌘K away." },
  { icon: Bell, title: "Notifications", body: "Hear about it when an agent finishes or needs you." },
  { icon: Workflow, title: "Diagrams", body: "Mermaid diagrams render right in the transcript." },
];
