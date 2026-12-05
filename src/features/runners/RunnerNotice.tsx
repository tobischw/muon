import { openPreferencesAt } from "@/features/preferences/host";
import type { RunnerId } from "@/lib/protocol";
import { connectionNotice } from "./runners";
import { RUNNERS } from "./settings";
import { useRunner } from "./store";

/** One quiet line above a remote thread's composer while its runner can't be reached. */
export function RunnerNotice({ runnerId }: { runnerId: RunnerId | undefined }) {
  const notice = connectionNotice(useRunner(runnerId));
  if (!notice) return null;
  return (
    <p role="status" className="mx-auto w-full max-w-3xl px-6 pt-2 text-sm text-muted-foreground">
      {notice.text}
      {notice.repair && (
        <>
          {" "}
          <button
            type="button"
            onClick={() => openPreferencesAt(RUNNERS)}
            className="text-foreground underline-offset-2 hover:underline"
          >
            Pair again in Settings
          </button>
        </>
      )}
    </p>
  );
}
