import { useEffect, useMemo, useState } from "react";
import { api } from "@/lib/api";
import type { ModelProfileSummary } from "@/lib/protocol";
import { usePreferences } from "@/features/preferences/store";
import { useWorkspace } from "@/store/workspace";
import { OWN_PROFILES_SETTING } from "./profile-builder";
import { profileOptions, type ProfileOption } from "./profiles";
import { useProviders } from "./store";

/**
 * Every model profile, with what each tier resolves to now. Refetched when model lists or the
 * user's own profiles change, since either can change what a tier resolves to.
 */
export function useModelProfiles(): ModelProfileSummary[] {
  const [profiles, setProfiles] = useState<ModelProfileSummary[]>([]);
  const models = useWorkspace((s) => s.models);
  const providers = useProviders((s) => s.providers);
  const loadProviders = useProviders((s) => s.load);
  const own = usePreferences((s) => s.prefs?.values[OWN_PROFILES_SETTING]);
  useEffect(() => void loadProviders(), [loadProviders]);
  useEffect(() => {
    let current = true;
    api
      .modelProfiles()
      .then((list) => current && setProfiles(list))
      // Without the list, the picker still offers following the thread's provider.
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [models, providers, own]);
  return profiles;
}

/** The model profiles to pick from, with each one's tiers in words. */
export function useModelProfileOptions(): ProfileOption[] {
  const profiles = useModelProfiles();
  const models = useWorkspace((s) => s.models);
  const providers = useProviders((s) => s.providers);
  return useMemo(() => profileOptions(profiles, models, providers), [profiles, models, providers]);
}
