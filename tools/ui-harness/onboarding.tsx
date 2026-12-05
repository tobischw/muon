// The first-run flow from fixtures, at /onboarding.html. `?theme=dark` renders dark mode, and
// `?step=<n>` presses Enter n times after load, walking past the earlier steps as a user would.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { TooltipProvider } from "@/components/ui/tooltip";
import { OnboardingFlow } from "@/features/onboarding/OnboardingFlow";
import { useProviders } from "@/features/providers/store";
import { previewTheme } from "@/features/themes/preview";
import type { KeyStatus, ProviderSummary, Settings } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import "./harness.css";
import { MODELS } from "./fixtures";

const params = new URLSearchParams(location.search);
const dark = params.get("theme") === "dark";
document.documentElement.classList.toggle("dark", dark);
// The brand art follows the appearance setting, not the class.
previewTheme({ appearance: dark ? "dark" : "light" });

function provider(id: string, name: string, keyStatus: KeyStatus, keyEnv: string | null = null): ProviderSummary {
  const models = MODELS.filter((m) => m.providerId === id);
  return { id, name, api: "openai-chat", builtIn: true, path: null, keyStatus, keyEnv, error: null, models, extensionId: null };
}

// OpenAI's key comes from the environment, so the key step can continue without typing one.
useProviders.setState({
  loaded: true,
  providers: [
    provider("anthropic", "Anthropic", "missing"),
    provider("openai", "OpenAI", "env", "OPENAI_API_KEY"),
    provider("gemini", "Gemini", "missing"),
    provider("openrouter", "OpenRouter", "missing"),
    provider("bedrock", "Amazon Bedrock", "missing"),
  ],
});
useWorkspace.setState({ models: MODELS, setDefaults: async () => {} });

const settings: Settings = { hasApiKey: false, onboarded: false, defaults: { model: MODELS[0].id, effort: "high", mode: "fullAuto" } };

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TooltipProvider>
      <OnboardingFlow settings={settings} hasProjects={false} onDone={() => {}} />
    </TooltipProvider>
  </StrictMode>,
);

const steps = Number(params.get("step") ?? 0);
for (let i = 1; i <= steps; i++) {
  setTimeout(() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true })), i * 300);
}
