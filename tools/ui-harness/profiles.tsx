// The model profile builder from fixtures, at /profiles.html: Anthropic and Gemini with saved keys,
// OpenAI from the environment, OpenRouter without a key. `?theme=dark` renders dark mode;
// `?edit=1` opens one of the user's own profiles instead of a new one.
import { StrictMode, useEffect } from "react";
import { createRoot } from "react-dom/client";
import { TooltipProvider } from "@/components/ui/tooltip";
import { withValue } from "@/features/preferences/model";
import { usePreferences } from "@/features/preferences/store";
import { draftFrom, OWN_PROFILES_SETTING, readOwnProfiles } from "@/features/providers/profile-builder";
import { openProfileBuilder } from "@/features/providers/profile-builder-store";
import { ProfileBuilderDialog } from "@/features/providers/ProfileBuilderDialog";
import { MODEL_PROFILE_SETTING, THREAD_PROFILE } from "@/features/providers/profiles";
import { useProviders } from "@/features/providers/store";
import type { JsonValue, ModelInfo, ModelProfileSummary, Preferences, ProviderSummary, TierModel } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import "./harness.css";
import { responses } from "./tauri-stub";

const params = new URLSearchParams(location.search);
if (params.get("theme") === "dark") document.documentElement.classList.add("dark");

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

const family = (providerId: string, glob: string, id: string): TierModel => ({ entry: `${providerId}:${glob}`, model: `${providerId}:${id}` });

const provider = (
  id: string,
  name: string,
  keyStatus: ProviderSummary["keyStatus"],
  models: ModelInfo[],
  tiers: ProviderSummary["tiers"],
): ProviderSummary => ({
  id,
  name,
  api: "openai-chat",
  builtIn: true,
  path: null,
  keyStatus,
  keyEnv: `${id.toUpperCase()}_API_KEY`,
  error: null,
  models,
  tiers,
  extensionId: "muon.providers",
});

const PROVIDERS: ProviderSummary[] = [
  provider(
    "anthropic",
    "Anthropic",
    "saved",
    [
      model("anthropic", "Anthropic", "claude-opus-5-5", "Claude Opus 5.5"),
      model("anthropic", "Anthropic", "claude-sonnet-5-5", "Claude Sonnet 5.5"),
      model("anthropic", "Anthropic", "claude-haiku-5-5", "Claude Haiku 5.5"),
    ],
    {
      frontier: [family("anthropic", "claude-opus-*", "claude-opus-5-5")],
      standard: [family("anthropic", "claude-sonnet-*", "claude-sonnet-5-5")],
      fast: [family("anthropic", "claude-haiku-*", "claude-haiku-5-5")],
    },
  ),
  provider(
    "openai",
    "OpenAI",
    "env",
    [model("openai", "OpenAI", "gpt-6-pro", "GPT-6 Pro"), model("openai", "OpenAI", "gpt-6", "GPT-6"), model("openai", "OpenAI", "gpt-6-mini", "GPT-6 mini")],
    {
      frontier: [family("openai", "gpt-*-pro", "gpt-6-pro")],
      standard: [family("openai", "gpt-[0-9]*", "gpt-6")],
      fast: [family("openai", "gpt-*-mini", "gpt-6-mini")],
    },
  ),
  provider(
    "gemini",
    "Google Gemini",
    "saved",
    [
      model("gemini", "Google Gemini", "gemini-4-pro", "Gemini 4 Pro"),
      model("gemini", "Google Gemini", "gemini-4-flash", "Gemini 4 Flash"),
      model("gemini", "Google Gemini", "gemini-4-flash-lite", "Gemini 4 Flash-Lite"),
    ],
    {
      frontier: [family("gemini", "gemini-*-pro", "gemini-4-pro")],
      standard: [family("gemini", "gemini-*-flash", "gemini-4-flash")],
      fast: [family("gemini", "gemini-*-flash-lite", "gemini-4-flash-lite")],
    },
  ),
  provider("openrouter", "OpenRouter", "missing", [], { frontier: [], standard: [], fast: [] }),
];
const MODELS = PROVIDERS.flatMap((p) => p.models);

const tier = (id: string) => ({ model: id, needsKeys: [] });
const PROFILES: ModelProfileSummary[] = [
  {
    id: "muon.providers/anthropic",
    title: "Anthropic",
    description: "",
    frontier: tier("anthropic:claude-opus-5-5"),
    standard: tier("anthropic:claude-sonnet-5-5"),
    fast: tier("anthropic:claude-haiku-5-5"),
  },
  {
    id: "muon.providers/balanced",
    title: "Best of each",
    description: "",
    frontier: tier("anthropic:claude-opus-5-5"),
    standard: tier("openai:gpt-6"),
    fast: tier("gemini:gemini-4-flash-lite"),
  },
];

const OWN: JsonValue = [{ id: "nightly", title: "Nightly runs", tiers: { frontier: "openai:gpt-*-pro", standard: ["anthropic:claude-sonnet-*"], fast: [] } }];

const spec = (key: string, title: string, value: JsonValue) => ({
  key,
  category: "Agents + Models",
  title,
  description: "",
  kind: { type: "json" as const },
  default: value,
  appliesTo: "engine" as const,
  extensionId: null,
});
let prefs: Preferences = {
  path: "/Users/dev/.muon/settings.json",
  text: "{}",
  values: { [MODEL_PROFILE_SETTING]: THREAD_PROFILE, [OWN_PROFILES_SETTING]: OWN },
  specs: [spec(MODEL_PROFILE_SETTING, "Model profile", THREAD_PROFILE), spec(OWN_PROFILES_SETTING, "Your model profiles", [])],
  problems: [],
  locked: [],
};

responses.providers = PROVIDERS;
responses.models = MODELS;
responses.model_profiles = PROFILES;
responses.preferences = () => prefs;
responses.set_preference = ({ key, value }: { key: string; value: JsonValue }) => (prefs = withValue(prefs, key, value));
useProviders.setState({ providers: PROVIDERS, loaded: true, error: null });
useWorkspace.setState({ models: MODELS });
usePreferences.setState({ prefs });

function Harness() {
  useEffect(() => openProfileBuilder(params.get("edit") ? draftFrom(readOwnProfiles(OWN)[0]) : draftFrom(), { select: true }), []);
  return (
    <TooltipProvider>
      <ProfileBuilderDialog />
    </TooltipProvider>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Harness />
  </StrictMode>,
);
