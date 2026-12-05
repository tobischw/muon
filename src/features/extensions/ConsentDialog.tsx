import { TriangleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import type { ExtensionSource } from "@/lib/protocol";
import { CapabilityList } from "./CapabilityList";
import { useConsent } from "./install";
import { addedCapabilities, formatBytes, plural, sourceDescription, trustNotice } from "./model";
import { useExtensions } from "./store";

/**
 * Asks before installing an extension, or an update that can do more than the installed version.
 * Lists everything it can do by risk; an update marks what's new.
 */
export function ConsentDialog() {
  const request = useConsent((s) => s.queue[0]);
  const sources = useExtensions((s) => s.sources);
  if (!request) return null;

  const { plan, publisher, answer } = request;
  const updating = plan.replaces !== null;
  const notice = trustNotice(plan.capabilities, publisher);
  const added = updating ? addedCapabilities(plan.capabilities, plan.newPermissions).length : 0;

  return (
    <Dialog open onOpenChange={(open) => !open && answer(false)}>
      <DialogContent className="flex max-h-[85vh] flex-col sm:max-w-xl">
        <DialogHeader>
          <DialogTitle className="text-lg">{updating ? `Update ${plan.displayName}?` : `Install ${plan.displayName}?`}</DialogTitle>
          <DialogDescription className="selectable">
            {plan.id} · {updating ? `${plan.replaces} → ${plan.version}` : plan.version} · {formatBytes(plan.size)} · {sourceDescription(plan.source, sources)}
          </DialogDescription>
          <SourceHash source={plan.source} />
        </DialogHeader>
        {notice && (
          <p className="flex items-start gap-2 text-sm font-medium">
            <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
            {notice}
          </p>
        )}
        {added > 0 && <p className="text-sm text-muted-foreground">{plural(added, "new capability", "new capabilities")} since {plan.replaces}.</p>}
        <div className="-mx-6 min-h-0 overflow-y-auto border-y px-6 py-4">
          <CapabilityList capabilities={plan.capabilities} newIds={updating ? plan.newPermissions : []} />
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={() => answer(false)}>
            Cancel
          </Button>
          <Button onClick={() => answer(true)}>{updating ? "Update" : "Install"}</Button>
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
