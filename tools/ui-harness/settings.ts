// Settings from fixtures: the settings the engine declares (titles only), the bundled
// providers plus a local one, and runners in every state, answered from the Tauri stub.
import type { ExtensionList, ModelInfo, ProviderSummary, RunnerSummary, SettingSpec } from "@/lib/protocol";
import { useExtensions } from "@/features/extensions/store";
import { responses } from "./tauri-stub";

/** The settings preferences.rs declares, so the nav shows the real categories and counts. */
const SETTINGS: [category: string, key: string, title: string][] = [
  ["Agents + Models", "agent.defaultModel", "Default model"],
  ["Agents + Models", "agent.defaultEffort", "Default effort"],
  ["Agents + Models", "agent.defaultMode", "Default permissions"],
  ["Agents + Models", "agent.smartModels", "Smart models"],
  ["Agents + Models", "agent.modelProfile", "Model profile"],
  ["Agents + Models", "agent.modelProfiles", "Your model profiles"],
  ["Agents + Models", "agent.efficientReads", "Efficient reads"],
  ["Agents + Models", "agent.visualProgress", "Visual progress"],
  ["Threads", "threads.useWorktrees", "Separate worktrees"],
  ["Threads", "threads.checkpoints", "Checkpoints"],
  ["Threads", "threads.autoCommit", "Commit as they go"],
  ["Threads", "threads.autoArchiveAfterHours", "Move idle threads to Done"],
  ["Threads", "threads.removeWorktreeOnArchive", "Clean up worktrees of done threads"],
  ["Threads", "threads.autoTitle", "Name threads automatically"],
  ["Threads", "threads.titleModel", "Model for thread names"],
  ["Threads", "threads.autoGroup", "Group threads automatically"],
  ["Threads", "chat.collapseRevisions", "Fold superseded attempts"],
  ["Threads", "chat.groupRepeatedTools", "Group repeated tool calls"],
  ["Permissions", "permissions.allowedCommands", "Always-allowed commands"],
  ["Tools", "tools.commandTimeoutSeconds", "Command time limit"],
  ["Instructions", "instructions.custom", "Custom instructions"],
  ["Context", "context.projectContext", "Project context"],
  ["Context", "context.buildAutomatically", "Build automatically"],
  ["Context", "context.autoRefresh", "Update automatically"],
  ["Context", "context.compactAtTokens", "Compact at"],
  ["Context", "context.smartCompaction", "Smart compaction"],
  ["Context", "context.cacheDuration", "Prompt cache"],
  ["Writing", "building.writingStyle", "Writing style"],
  ["Projects", "projects.root", "Projects folder"],
  ["Appearance", "appearance.theme", "Theme"],
  ["Appearance", "appearance.colorTheme", "Color theme"],
  ["Appearance", "appearance.uiFont", "Font"],
  ["Appearance", "appearance.fontSize", "Text size"],
  ["Appearance", "appearance.codeFontSize", "Code size"],
  ["Appearance", "workspace.activityBar", "Activity bar"],
  ["Editor", "editor.theme", "Editor theme"],
  ["Editor", "editor.wordWrap", "Word wrap"],
  ["Editor", "editor.diffSideBySide", "Side-by-side diffs"],
  ["Editor", "preview.associations", "Open with"],
  ["Runners", "runners.list", "Runners"],
  ["Runners", "runners.defaultTarget", "Run new threads on"],
  ["Marketplace", "extensions.marketplaces", "Marketplaces"],
  ["Marketplace", "extensions.checkForUpdates", "Check for updates"],
  ["Marketplace", "extensions.autoUpdate", "Update automatically"],
  ["Marketplace", "runtimes.autoInstall", "Install runtimes automatically"],
  ["External agents", "externalAgents.disabled", "Turned off"],
  ["External agents", "externalAgents.maxAgentCallsPerTurn", "Agent calls per turn"],
  ["Notifications", "notifications.native", "System notifications"],
  ["Updates", "updates.checkAutomatically", "Check for updates automatically"],
];

export const SETTING_SPECS: SettingSpec[] = SETTINGS.map(([category, key, title]) => ({
  key,
  category,
  title,
  description: "",
  kind: { type: "boolean" },
  default: true,
  appliesTo: "engine",
  extensionId: null,
}));

const model = (providerId: string, provider: string, id: string, label: string): ModelInfo => ({
  id: `${providerId}:${id}`,
  label,
  provider,
  providerId,
  note: "curated",
  available: true,
  contextWindow: 200_000,
  pricing: null,
});

const builtIn = (id: string, name: string, api: ProviderSummary["api"], keyStatus: ProviderSummary["keyStatus"], keyEnv: string, models: ModelInfo[]): ProviderSummary => ({
  id,
  name,
  api,
  builtIn: true,
  path: null,
  keyStatus,
  keyEnv,
  error: null,
  models,
  tiers: { frontier: [], standard: [], fast: [] },
  extensionId: "muon.providers",
});

const PROVIDERS: ProviderSummary[] = [
  builtIn("anthropic", "Anthropic", "anthropic-messages", "saved", "ANTHROPIC_API_KEY", [model("anthropic", "Anthropic", "claude-opus-5-5", "Claude Opus 5.5")]),
  builtIn("openai", "OpenAI", "openai-responses", "env", "OPENAI_API_KEY", []),
  builtIn("gemini", "Google Gemini", "gemini", "saved", "GEMINI_API_KEY", []),
  builtIn("openrouter", "OpenRouter", "openai-chat", "missing", "OPENROUTER_API_KEY", []),
  builtIn("bedrock", "Amazon Bedrock", "bedrock", "missing", "AWS_BEARER_TOKEN_BEDROCK", []),
  {
    id: "ollama",
    name: "Ollama",
    api: "openai-chat",
    builtIn: false,
    path: "/Users/dev/.muon/providers/ollama.json",
    keyStatus: "notNeeded",
    keyEnv: null,
    error: null,
    models: [],
    tiers: { frontier: [], standard: [], fast: [] },
    extensionId: null,
  },
];

const RUNNERS: RunnerSummary[] = [
  { id: "local", name: "This Mac", url: "", local: true, isDefault: true, state: "connected" },
  { id: "r_studio", name: "Mac Studio", url: "https://studio.tail84a1.ts.net:7390", local: false, isDefault: false, state: "connected" },
  { id: "r_build", name: "Linux build box", url: "https://build.tail84a1.ts.net:7390", local: false, isDefault: false, state: "connected" },
  { id: "r_gpu", name: "GPU worker", url: "https://gpu.tail84a1.ts.net:7390", local: false, isDefault: false, state: "unreachable", error: "connection refused" },
];

/** Answers what the Providers and Runners sections ask the engine for. */
export function stubSettings(): void {
  responses.providers = PROVIDERS;
  responses.models = PROVIDERS.flatMap((p) => p.models);
  responses.provider_limits = [];
  responses.model_profiles = [];
  responses.list_runners = RUNNERS;
  // "from Model providers" rather than the bare id, as once the extension list has loaded.
  useExtensions.setState({ list: { extensions: [{ id: "muon.providers", displayName: "Model providers" }] } as unknown as ExtensionList });
}
