// The page's copy, kept out of the components so the sections stay layout only.
import type { LucideIcon } from "lucide-react";
import { Bell, BookOpen, Camera, Command, CornerDownRight, FileDiff, FileText, History, ListChecks, SlidersHorizontal, SquareTerminal, Workflow } from "lucide-react";
import type { Scene } from "@brand/scenes.ts";
import { connectScene, gaugeScene } from "@brand/scenes.ts";
import { checkpointScene, parallelScene, threadsScene, worktreeScene } from "@site/scenes";

export const VERSION = "0.1.0";

/** Where the download buttons point. Replace with the release asset once builds are published. */
export const DOWNLOAD_URL = `/downloads/Muon_${VERSION}_aarch64.dmg`;

export interface Pillar {
  scene: Scene;
  title: string;
  body: string;
}

/** The threaded model, one piece at a time, each with its own dithered art. */
export const PILLARS: Pillar[] = [
  {
    scene: threadsScene,
    title: "Threads, not one long chat",
    body: "Start a thread for each task. Threads run side by side, and each keeps its own context, so one job never muddles another.",
  },
  {
    scene: parallelScene,
    title: "Subagents in parallel",
    body: "An agent can split its work across subagents that run at the same time. Each appears in the tree with its own transcript, status and cost.",
  },
  {
    scene: worktreeScene,
    title: "A branch for every thread",
    body: "Each thread works in its own git worktree, so agents never touch your checkout or each other. Commit and merge when you're happy.",
  },
  {
    scene: checkpointScene,
    title: "Checkpoints and forks",
    body: "Every turn is saved as a checkpoint. Fork from any turn to try a different approach and keep the first one.",
  },
  {
    scene: gaugeScene,
    title: "You set the limits",
    body: "Choose Ask, Auto-edit or Full auto. Reads never ask, and “Always allow” saves a rule like pnpm test * for the project.",
  },
  {
    scene: connectScene,
    title: "Use the models you like",
    body: "Anthropic, OpenAI, Gemini, OpenRouter and Amazon Bedrock are built in. Add Ollama, LM Studio or a proxy with a short JSON file.",
  },
];

export interface Detail {
  icon: LucideIcon;
  title: string;
  body: string;
}

export const DETAILS: Detail[] = [
  { icon: ListChecks, title: "Task lists", body: "Agents plan in a live task list you can watch and edit." },
  { icon: CornerDownRight, title: "Steer mid-run", body: "Send a message while an agent works. It reads it at the next step, or after the turn." },
  { icon: SlidersHorizontal, title: "Questions and widgets", body: "Agents ask multiple-choice questions and show forms, tables and live previews." },
  { icon: Camera, title: "Screenshots", body: "Agents screenshot what they build and look at it before calling it done." },
  { icon: FileDiff, title: "Changes and files", body: "Review diffs, browse the worktree and edit in a full code editor." },
  { icon: SquareTerminal, title: "Processes", body: "Dev servers and commands that agents start, with their live output." },
  { icon: BookOpen, title: "Project context", body: "A short document about your project, written once and given to every agent." },
  { icon: History, title: "Nothing lost on quit", body: "Threads reopen exactly as you left them, and interrupted turns pick up again." },
  { icon: FileText, title: "Claude Code setups", body: "CLAUDE.md, AGENTS.md and skills in .claude/skills work as they are." },
  { icon: Command, title: "Command palette", body: "Every panel and action is one ⌘K away." },
  { icon: Bell, title: "Notifications", body: "Hear about it when an agent finishes or needs you." },
  { icon: Workflow, title: "Diagrams", body: "Mermaid diagrams render right in the transcript." },
];
