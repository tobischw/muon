// What Muon is for, in the words both the landing page (site/) and onboarding use, so the two
// can't drift. Imports carry `.ts` so the site and plain Node scripts can load it too.
import { checkpointScene, parallelScene, threadsScene, worktreeScene } from "./pillar-scenes.ts";
import { connectScene, gaugeScene, type Scene } from "./scenes.ts";

/** The one-line pitch. */
export const HEADLINE = "Run many agents. Follow every one.";

/** What Muon is, under the headline. */
export const SUMMARY =
  "Muon is a desktop app for building software with AI agents. Each task gets its own thread, branch and subagents, and you can see what every one of them is doing right now.";

export interface Pillar {
  scene: Scene;
  title: string;
  /** The full explanation, for the landing page. */
  body: string;
  /** One sentence, for places with little room, like onboarding. */
  brief: string;
}

/** The threaded model, one piece at a time, each with its own dithered art. In the order the landing page tells it. */
export const PILLARS = {
  threads: {
    scene: threadsScene,
    title: "Threads, not one long chat",
    body: "Start a thread for each task. Threads run side by side, and each keeps its own context, so one job never muddles another.",
    brief: "Each task gets its own thread and context, and threads run side by side.",
  },
  subagents: {
    scene: parallelScene,
    title: "Subagents in parallel",
    body: "An agent can split its work across subagents that run at the same time. Each appears in the tree with its own transcript, status and cost.",
    brief: "An agent can split big jobs across subagents that run at the same time.",
  },
  branches: {
    scene: worktreeScene,
    title: "A branch for every thread",
    body: "Each thread works in its own git worktree, so agents never touch your checkout or each other. Commit and merge when you're happy.",
    brief: "Each thread works in its own git worktree, so your checkout stays untouched.",
  },
  checkpoints: {
    scene: checkpointScene,
    title: "Checkpoints and forks",
    body: "Every turn is saved as a checkpoint. Fork from any turn to try a different approach and keep the first one.",
    brief: "Every turn is saved, and you can fork from any of them to try another approach.",
  },
  limits: {
    scene: gaugeScene,
    title: "You set the limits",
    body: "Choose Ask, Auto-edit or Auto-allow. Reads never ask, and “Always allow” saves a rule like pnpm test * for the project.",
    brief: "Choose how much agents do before they ask, and change it any time.",
  },
  models: {
    scene: connectScene,
    title: "Use the models you like",
    body: "Anthropic, OpenAI, Gemini, OpenRouter and Amazon Bedrock are built in. Add Ollama, LM Studio or a proxy with a short JSON file.",
    brief: "Anthropic, OpenAI, Gemini, OpenRouter and Amazon Bedrock are built in, and local models work too.",
  },
} satisfies Record<string, Pillar>;
