// The docs' table of contents: the sidebar's groups and pages, in reading order. Each page is the
// markdown file pages/<slug>.md (pages/index.md for the empty slug). Pure data, so the build can
// read it too (vite.config.ts writes an HTML file for every page, for static hosting).

export interface DocPage {
  /** The path under /docs, like "multiplayer/relays". Empty for the docs' home page. */
  slug: string;
  title: string;
}

export interface DocGroup {
  title: string;
  pages: DocPage[];
}

export const DOCS: DocGroup[] = [
  {
    title: "Getting started",
    pages: [
      { slug: "", title: "Introduction" },
      { slug: "getting-started/install", title: "Install and update" },
      { slug: "getting-started/first-launch", title: "First launch" },
      { slug: "getting-started/first-project", title: "Your first project" },
      { slug: "getting-started/first-thread", title: "Your first thread" },
    ],
  },
  {
    title: "Core concepts",
    pages: [
      { slug: "concepts/threads", title: "Threads" },
      { slug: "concepts/subagents", title: "Subagents" },
      { slug: "concepts/worktrees", title: "Worktrees and branches" },
      { slug: "concepts/checkpoints", title: "Checkpoints and forks" },
      { slug: "concepts/permissions", title: "Permission modes" },
      { slug: "concepts/artifacts", title: "Artifacts" },
      { slug: "concepts/done", title: "Done" },
    ],
  },
  {
    title: "Working with agents",
    pages: [
      { slug: "agents/composer", title: "The composer" },
      { slug: "agents/questions", title: "Questions and approvals" },
      { slug: "agents/tasks", title: "Tasks" },
      { slug: "agents/processes", title: "Processes and the terminal" },
      { slug: "agents/browser", title: "The browser panel" },
      { slug: "agents/scheduling", title: "Scheduled threads and reminders" },
      { slug: "agents/skills", title: "Skills" },
      { slug: "agents/memory", title: "Project memory" },
      { slug: "agents/project-context", title: "Project context" },
    ],
  },
  {
    title: "Models",
    pages: [
      { slug: "models/providers", title: "Providers" },
      { slug: "models/key-commands", title: "Keys from a command" },
      { slug: "models/smart-models", title: "Smart models and profiles" },
      { slug: "models/token-savings", title: "Spending fewer tokens" },
    ],
  },
  {
    title: "Workspace",
    pages: [
      { slug: "workspace/dock", title: "The dock and panels" },
      { slug: "workspace/git", title: "The Git panel" },
      { slug: "workspace/activity-bar", title: "The activity bar" },
      { slug: "workspace/layouts", title: "Layouts" },
      { slug: "workspace/command-palette", title: "⌘K and shortcuts" },
      { slug: "workspace/settings", title: "Settings" },
    ],
  },
  {
    title: "Extensions",
    pages: [
      { slug: "extensions/overview", title: "What extensions do" },
      { slug: "extensions/bundled", title: "Built-in extensions" },
      { slug: "extensions/installing", title: "Installing extensions" },
      { slug: "extensions/building", title: "Building an extension" },
      { slug: "extensions/mcp", title: "MCP servers" },
    ],
  },
  {
    title: "Beyond this Mac",
    pages: [
      { slug: "remote/runners", title: "Remote runners" },
      { slug: "remote/external-agents", title: "External agents" },
    ],
  },
  {
    title: "Multiplayer",
    pages: [
      { slug: "multiplayer", title: "Overview" },
      { slug: "multiplayer/pair", title: "Pair with a friend" },
      { slug: "multiplayer/small-team", title: "A small team" },
      { slug: "multiplayer/company", title: "A company" },
      { slug: "multiplayer/joining", title: "Joining someone's project" },
    ],
  },
  {
    title: "Multiplayer reference",
    pages: [
      { slug: "multiplayer/sharing", title: "Sharing a project" },
      { slug: "multiplayer/roles", title: "Roles" },
      { slug: "multiplayer/whats-shared", title: "What's shared" },
      { slug: "multiplayer/keys", title: "Whose keys pay" },
      { slug: "multiplayer/turns", title: "Turns" },
      { slug: "multiplayer/presence", title: "Presence" },
      { slug: "multiplayer/relays", title: "Running a relay" },
      { slug: "multiplayer/sso", title: "Company sign-in" },
      { slug: "multiplayer/teams", title: "Teams and managed settings" },
      { slug: "multiplayer/security", title: "Security model" },
      { slug: "multiplayer/protocol", title: "Chamber, the protocol" },
      { slug: "multiplayer/roadmap", title: "Roadmap" },
      { slug: "multiplayer/limits", title: "Known limits" },
    ],
  },
];
