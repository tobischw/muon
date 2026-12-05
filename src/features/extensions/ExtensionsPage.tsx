import { Ellipsis } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { checkForUpdates, installFromFile, installFromFolder, linkDevFolder, reloadDev, setSafeMode } from "./actions";
import { ExtensionDetail } from "./ExtensionDetail";
import { ExtensionSidebar } from "./ExtensionSidebar";
import { ManageSourcesDialog } from "./ManageSourcesDialog";
import { useExtensions } from "./store";
import { openManageSources, useExtensionsView } from "./view";

/** The Extensions tab: lists on the left, the selected extension on the right. Fills its container. */
export function ExtensionsPage() {
  const selected = useExtensionsView((s) => s.selected);
  return (
    <div className="flex h-full min-h-0 flex-col bg-background">
      <Toolbar />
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

function Toolbar() {
  const safeMode = useExtensions((s) => s.list?.safeMode ?? false);
  return (
    <div className="flex h-12 shrink-0 items-center gap-2 border-b px-4">
      <div className="flex-1" />
      <Button variant="ghost" size="sm" onClick={openManageSources}>
        Manage sources…
      </Button>
      <Button variant="ghost" size="sm" aria-pressed={safeMode} onClick={() => void setSafeMode(!safeMode)} className="aria-pressed:bg-secondary">
        Safe mode
      </Button>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="ghost" size="icon-sm" aria-label="More">
            <Ellipsis />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="min-w-56">
          <DropdownMenuItem onSelect={() => void checkForUpdates()}>Check for updates</DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem onSelect={() => void installFromFolder()}>Install from folder…</DropdownMenuItem>
          <DropdownMenuItem onSelect={() => void installFromFile()}>Install from file…</DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem onSelect={() => void linkDevFolder()}>Link development folder…</DropdownMenuItem>
          <DropdownMenuItem onSelect={() => void reloadDev()}>Reload development extensions</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}

/** While safe mode is on, every page of the tab says so, with the way out. */
function SafeModeBanner() {
  const safeMode = useExtensions((s) => s.list?.safeMode ?? false);
  if (!safeMode) return null;
  return (
    <div role="status" className="flex h-10 shrink-0 items-center gap-3 border-b px-4 text-sm">
      <span className="font-medium">Safe mode</span>
      <span className="text-muted-foreground">Only built-in extensions are running.</span>
      <span className="flex-1" />
      <Button variant="outline" size="xs" onClick={() => void setSafeMode(false)}>
        Leave safe mode
      </Button>
    </div>
  );
}
