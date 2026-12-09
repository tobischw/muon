// Fills in what an older engine leaves out. Under `pnpm dev:steady` the UI reloads on ⌘R while the
// engine keeps running the build it started with, so a field added to the protocol since then is
// simply missing, and a panel that spreads or maps it crashes. Event logs on disk are old-shaped
// too. Only arrays, objects and flags are filled: their absence crashes, a missing string doesn't.
import type {
  ContributionSummary,
  ExtensionDetail,
  ExtensionList,
  ExtensionSummary,
  ExternalAgentSummary,
  ExternalFilePolicy,
  McpServerStatus,
  ProcessInfo,
  ProjectHookFileStatus,
  ProviderSummary,
  UiContributions,
} from "./protocol";

/** `value` with each of `defaults`' keys set where it's missing (undefined or null). */
export function withDefaults<T extends object>(value: T, defaults: { [K in keyof T]?: T[K] }): T {
  const filled = { ...value };
  for (const key of Object.keys(defaults) as (keyof T)[]) {
    if (filled[key] == null) filled[key] = defaults[key] as T[keyof T];
  }
  return filled;
}

export const normalizeMcpServer = (server: McpServerStatus): McpServerStatus => withDefaults(server, { details: [] });

export const normalizeHookFile = (file: ProjectHookFileStatus): ProjectHookFileStatus => withDefaults(file, { hooks: [] });

export const normalizeProcess = (process: ProcessInfo): ProcessInfo =>
  withDefaults(process, { ports: [], callId: null, background: false, terminal: false, pid: null, endedAt: null });

export function normalizeProvider(provider: ProviderSummary): ProviderSummary {
  return withDefaults(provider, { models: [], extensionId: null, keyEnv: null, error: null, path: null, local: false, tiers: { frontier: [], standard: [], fast: [] } });
}

export function normalizeExtension(extension: ExtensionSummary): ExtensionSummary {
  const filled = withDefaults(extension, {
    categories: [],
    problems: [],
    runtimeProblems: [],
    contributes: [],
    pendingPermissions: [],
    byOrganization: false,
    update: null,
    projectOverride: null,
    reloadedAt: null,
    icon: null,
    guardOff: null,
  });
  return filled.update ? { ...filled, update: withDefaults(filled.update, { newPermissions: [] }) } : filled;
}

export function normalizeExtensionList(list: ExtensionList): ExtensionList {
  const filled = withDefaults(list, { extensions: [], recommended: [], safeMode: false });
  return { ...filled, extensions: filled.extensions.map(normalizeExtension) };
}

const EMPTY_CONTRIBUTION_SUMMARY: ContributionSummary = {
  skills: [],
  instructions: [],
  writingStyles: [],
  providers: [],
  mcpServers: [],
  commands: [],
  settings: [],
  themes: [],
  editorThemes: [],
  previews: [],
  panels: [],
  permissionPresets: [],
  layoutProfiles: [],
  sharingPresets: [],
  teams: [],
  runnerProfiles: [],
  composerActions: [],
  taskListActions: [],
  statusItems: [],
  menus: [],
  threadMarks: [],
  hooks: [],
  externalAgents: [],
  main: null,
};

export function normalizeExtensionDetail(detail: ExtensionDetail): ExtensionDetail {
  const filled = withDefaults({ ...detail, ...normalizeExtension(detail) }, {
    readme: null,
    changelog: null,
    capabilities: [],
    contributions: EMPTY_CONTRIBUTION_SUMMARY,
  });
  return { ...filled, contributions: withDefaults(filled.contributions, EMPTY_CONTRIBUTION_SUMMARY) };
}

export function normalizeContributions(contributions: UiContributions): UiContributions {
  return withDefaults(contributions, {
    themes: [],
    editorThemes: [],
    commands: [],
    composerActions: [],
    taskListActions: [],
    statusItems: [],
    previews: [],
    panels: [],
    mains: [],
    presetSuggestions: [],
    layoutProfiles: [],
    layoutSuggestions: [],
    sharingPresets: [],
    menus: [],
    threadMarks: [],
    granted: {},
  });
}

const DEFAULT_FILE_POLICY: ExternalFilePolicy = {
  access: "ask",
  globs: [],
  declaredAccess: "ask",
  declaredGlobs: [],
  userAccess: null,
  userGlobs: [],
};

export function normalizeExternalAgent(agent: ExternalAgentSummary): ExternalAgentSummary {
  const filled = withDefaults(agent, { files: DEFAULT_FILE_POLICY, enabled: true, takesToken: false, file: null, credential: null, card: null });
  return { ...filled, files: withDefaults(filled.files, DEFAULT_FILE_POLICY) };
}
