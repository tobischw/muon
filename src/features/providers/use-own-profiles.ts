import { useMemo } from "react";
import type { JsonValue } from "@/lib/protocol";
import { usePreferences } from "@/features/preferences/store";
import { OWN_PROFILES_SETTING, ownProfileKey, readOwnProfiles, removeProfile, type OwnProfile } from "./profile-builder";
import { MODEL_PROFILE_SETTING, THREAD_PROFILE } from "./profiles";

/** The user's own model profiles, and how to save or delete them. */
export function useOwnProfiles() {
  const value = usePreferences((s) => s.prefs?.values[OWN_PROFILES_SETTING]);
  const chosen = usePreferences((s) => s.prefs?.values[MODEL_PROFILE_SETTING]);
  const setPreference = usePreferences((s) => s.set);
  const profiles = useMemo(() => readOwnProfiles(value), [value]);
  const write = (list: OwnProfile[]) => setPreference(OWN_PROFILES_SETTING, list as unknown as JsonValue);
  const remove = async (id: string) => {
    // A deleted profile can't serve threads; fall back to the default before it goes.
    if (chosen === ownProfileKey(id)) await setPreference(MODEL_PROFILE_SETTING, THREAD_PROFILE);
    await write(removeProfile(profiles, id));
  };
  return { profiles, write, remove };
}
