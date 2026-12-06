import { Shield } from "lucide-react";
import { Button } from "@/components/ui/button";
import { setSafeMode } from "./actions";
import { ExtensionDetail } from "./ExtensionDetail";
import { ExtensionSidebar } from "./ExtensionSidebar";
import { ManageSourcesDialog } from "./ManageSourcesDialog";
import { useExtensions } from "./store";
import { useExtensionsView } from "./view";

/** The Extensions tab: lists on the left, the selected extension on the right. Fills its container. */
export function ExtensionsPage() {
  const selected = useExtensionsView((s) => s.selected);
  return (
    <div className="flex h-full min-h-0 flex-col bg-background">
      <SafeModeBanner />
      <div className="flex min-h-0 flex-1">
        <ExtensionSidebar />
        <main className="min-w-0 flex-1 overflow-y-auto">
          {selected ? (
            <ExtensionDetail key={`${selected.id}\0${selected.source ?? ""}`} selection={selected} />
          ) : (
            <p className="grid h-full place-items-center text-sm text-muted-foreground">Select an extension</p>
          )}
        </main>
      </div>
      <ManageSourcesDialog />
    </div>
  );
}

/** While safe mode is on, every page of the tab says so, with the way out. */
function SafeModeBanner() {
  const safeMode = useExtensions((s) => s.list?.safeMode ?? false);
  if (!safeMode) return null;
  return (
    <div role="status" className="flex h-10 shrink-0 items-center gap-2 border-b px-4 text-sm">
      <Shield aria-hidden className="size-4" />
      <span className="font-medium">Safe mode</span>
      <span className="text-muted-foreground">Only built-in extensions are running.</span>
      <span className="flex-1" />
      <Button variant="outline" size="xs" onClick={() => void setSafeMode(false)}>
        Leave safe mode
      </Button>
    </div>
  );
}
