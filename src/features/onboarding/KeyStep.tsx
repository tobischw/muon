import { useEffect, useMemo, useState } from "react";
import { connectScene } from "@/features/brand";
import { DEFAULT_PROVIDER_ID, findModel, isUsable, KeyField, preferredModel, useProviders } from "@/features/providers";
import type { ProviderSummary } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { ProviderChoice } from "./ProviderChoice";
import { StepLayout } from "./StepLayout";

interface KeyStepProps {
  /** The draft default model. */
  model: string;
  /** Continues with the default model to use: the draft's, or the chosen provider's best. */
  onNext: (model: string) => void;
}

/** Step 1: nothing works without a provider to call. Pick one and give it a key (or use one found in the environment). */
export function KeyStep({ model, onNext }: KeyStepProps) {
  const all = useProviders((s) => s.providers);
  const error = useProviders((s) => s.error);
  const providers = useMemo(() => all.filter((p) => p.error === null), [all]);
  const modelProvider = useWorkspace((s) => findModel(s.models, model)?.providerId ?? DEFAULT_PROVIDER_ID);
  const [choice, setChoice] = useState<string | null>(null);

  useEffect(() => {
    void useProviders.getState().load();
  }, []);

  const chosen = providers.find((p) => p.id === choice) ?? initialChoice(providers, modelProvider);
  const fromEnv = providers.filter((p) => p.keyStatus === "env" && p.keyEnv);

  const next = (provider: ProviderSummary) =>
    onNext(provider.id === modelProvider ? model : (preferredModel(provider)?.id ?? model));

  return (
    <StepLayout
      art={connectScene}
      title="Connect a model provider"
      hint="Keys are stored on this Mac and used only to call the provider."
      primary={{ label: "Continue", onClick: () => chosen && next(chosen), disabled: !chosen || !isUsable(chosen) }}
    >
      {chosen && (
        <div className="flex flex-col gap-3">
          <ProviderChoice providers={providers} value={chosen.id} onChange={setChoice} />
          {chosen.keyStatus !== "notNeeded" && <KeyField key={chosen.id} provider={chosen} autoFocus onSaved={() => next(chosen)} />}
          {fromEnv.length > 0 && (
            <p className="text-sm text-muted-foreground">
              Found {fromEnv.map((p) => `$${p.keyEnv}`).join(", ")} in your environment. You can continue with it.
            </p>
          )}
        </div>
      )}
      {error && <p className="selectable text-sm break-words text-destructive">{error}</p>}
    </StepLayout>
  );
}

/** The default model's provider if it's ready, else one with a key from the environment, else the default model's. */
function initialChoice(providers: ProviderSummary[], modelProvider: string): ProviderSummary | undefined {
  const current = providers.find((p) => p.id === modelProvider);
  if (current && isUsable(current)) return current;
  return providers.find(isUsable) ?? current ?? providers[0];
}
