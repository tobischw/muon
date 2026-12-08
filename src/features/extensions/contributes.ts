// The Contributes filter: what an extension adds, by the manifest's `contributes` keys, which the
// marketplace protocol's `contributes` search parameter takes too. External agents come first so
// they're easy to reach.

export const CONTRIBUTION_KINDS = [
  "externalAgents",
  "themes",
  "editorThemes",
  "mcpServers",
  "providers",
  "skills",
  "commands",
  "hooks",
  "panels",
  "menus",
  "threadMarks",
  "previews",
  "settings",
] as const;

export type ContributionKind = (typeof CONTRIBUTION_KINDS)[number];

export const CONTRIBUTION_LABEL: Record<ContributionKind, string> = {
  externalAgents: "External agents",
  themes: "Themes",
  editorThemes: "Editor themes",
  mcpServers: "MCP servers",
  providers: "Model providers",
  skills: "Skills",
  commands: "Commands",
  hooks: "Hooks",
  panels: "Panels",
  menus: "Menu items",
  threadMarks: "Thread marks",
  previews: "File previews",
  settings: "Settings",
};

/** Whether something adding `kinds` passes the filter; null lets everything through. */
export function contributesKind(kinds: readonly string[], filter: string | null): boolean {
  return filter === null || kinds.includes(filter);
}

/** The search query's `contributes` for a filter. */
export function contributesQuery(filter: string | null): string[] {
  return filter === null ? [] : [filter];
}
