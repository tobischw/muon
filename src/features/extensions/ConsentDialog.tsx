import { TriangleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import type { ExtensionSource } from "@/lib/protocol";
import { CapabilityList } from "./CapabilityList";
import { useConsent } from "./install";
import { formatBytes, sourceDescription, trustNotice, updateChanges } from "./model";
import { useExtensions } from "./store";

/**
 * Asks before installing an extension, or an update that can do more than the installed version or
 * runs, matches or connects to something else. Lists everything it can do by risk; an update marks
 * what's new and what changed.
 */
export function ConsentDialog() {
  const request = useConsent((s) => s.queue[0]);
  const sources = useExtensions((s) => s.sources);
  if (!request) return null;

  const { plan, publisher, answer } = request;
  const updating = plan.replaces !== null;
  const linking = plan.source.kind === "dev";
  const title = linking ? (updating ? `Allow more for ${plan.displayName}?` : `Link ${plan.displayName}?`) : updating ? `Update ${plan.displayName}?` : `Install ${plan.displayName}?`;
  const confirm = linking ? (updating ? "Allow" : "Link") : updating ? "Update" : "Install";
  const notice = trustNotice(plan.capabilities, publisher);
  const changes = updating ? updateChanges(plan.capabilities, plan.newPermissions) : null;

  return (
    <Dialog open onOpenChange={(open) => !open && answer(false)}>
      <DialogContent className="flex max-h-[85vh] flex-col sm:max-w-xl">
        <DialogHeader>
          <DialogTitle className="text-lg">{title}</DialogTitle>
          <DialogDescription className="selectable">
            {plan.id} · {updating && !linking ? `${plan.replaces} → ${plan.version}` : plan.version} · {formatBytes(plan.size)} · {sourceDescription(plan.source, sources)}
          </DialogDescription>
          <SourceHash source={plan.source} />
        </DialogHeader>
        {notice && (
          <p className="flex items-start gap-2 text-sm font-medium">
            <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
            {notice}
          </p>
        )}
        {changes && (
          <p className="text-sm text-muted-foreground">
            {changes} since {linking ? "you linked it; they're off until you allow them" : plan.replaces}.
          </p>
        )}
        <div className="-mx-6 min-h-0 overflow-y-auto border-y px-6 py-4">
          <CapabilityList capabilities={plan.capabilities} newIds={updating ? plan.newPermissions : []} />
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={() => answer(false)}>
            Cancel
          </Button>
          <Button onClick={() => answer(true)}>{confirm}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** For a package file, the checksum that will be recorded. */
function SourceHash({ source }: { source: ExtensionSource }) {
  if (source.kind !== "file") return null;
  return <code className="selectable font-mono text-xs break-all text-muted-foreground">sha256 {source.sha256}</code>;
}
