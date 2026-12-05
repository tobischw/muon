import { useMemo } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import { guardNotices, type GuardNotice } from "./guard-off";
import { setupLine } from "./runtime-setup";
import { errorMessage, useExtensions } from "./store";
import { showExtension } from "./view";

/** One quiet line under the title bar, in every view, while an extension's guard hooks can't run. */
export function GuardOffBanner() {
  const extensions = useExtensions((s) => s.list?.extensions);
  const notices = useMemo(() => guardNotices(extensions ?? []), [extensions]);
  return notices.map((notice) => <GuardOffLine key={notice.extensionId} notice={notice} />);
}

function GuardOffLine({ notice }: { notice: GuardNotice }) {
  const setup = useExtensions((s) => s.runtimeSetups[notice.extensionId]);
  const { runtime } = notice;
  const setUp = (runtime: string) =>
    api.setupRuntime(runtime, notice.extensionId).catch((err) => toast.error(`Couldn't set up ${runtime}`, { description: errorMessage(err) }));
  return (
    <div role="status" className="flex h-9 shrink-0 items-center justify-center gap-3 border-b px-4 text-sm text-muted-foreground">
      <span className="truncate">{setup ? setupLine(setup) : notice.text}</span>
      {runtime && !setup && (
        <Button size="xs" variant="outline" onClick={() => setUp(runtime)}>
          Set up {runtime}
        </Button>
      )}
      <Button size="xs" variant="ghost" onClick={() => showExtension(notice.extensionId)}>
        Details
      </Button>
    </div>
  );
}
