import { useLoad } from "@/hooks/use-load";
import { api } from "@/lib/api";
import { capabilityHeadline } from "./model";
import { useExtensions } from "./store";
import { showExtension } from "./view";

/** Under an extension's settings heading: what it can do, in one line, and a way to its page. */
export function ExtensionSettingsSummary({ extensionId }: { extensionId: string }) {
  const generation = useExtensions((s) => s.list?.generation ?? 0);
  const projectId = useExtensions((s) => s.projectId);
  const detail = useLoad(`${extensionId}\0${generation}\0${projectId}`, () => api.extensionDetail(extensionId, projectId));
  return (
    <p className="flex items-baseline gap-2 pb-2 pl-5 text-sm text-muted-foreground">
      {detail.status === "ready" && <span>{capabilityHeadline(detail.data.capabilities)}</span>}
      <button
        type="button"
        onClick={() => showExtension(extensionId)}
        className="underline-offset-2 hover:text-foreground hover:underline"
      >
        Open in Extensions
      </button>
    </p>
  );
}
