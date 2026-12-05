import { openPreferencesAt } from "@/features/preferences/host";

/** Toast text after "Always": what changed, with a link to the setting. */
export function AutoCleanupNote({ hours }: { hours: number }) {
  return (
    <>
      Finished threads now move to Done after {hours} hours.{" "}
      <button type="button" className="underline underline-offset-2 hover:text-foreground" onClick={() => openPreferencesAt("Threads")}>
        Change in Settings.
      </button>
    </>
  );
}
