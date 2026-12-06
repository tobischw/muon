import { Ellipsis, FileArchive, FolderInput, FolderSymlink, RefreshCw, RotateCw, Shield, Store } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { checkForUpdates, installFromFile, installFromFolder, linkDevFolder, reloadDev, setSafeMode } from "./actions";
import { useExtensions } from "./store";
import { openManageSources } from "./view";

/** The page's actions, beside the search field: the safe mode toggle and the menu with the rest. */
export function ExtensionActions() {
  return (
    <div className="flex shrink-0 items-center">
      <SafeModeToggle />
      <MoreMenu />
    </div>
  );
}

function SafeModeToggle() {
  const safeMode = useExtensions((s) => s.list?.safeMode ?? false);
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Safe mode"
          aria-pressed={safeMode}
          onClick={() => void setSafeMode(!safeMode)}
          className="text-muted-foreground hover:text-foreground aria-pressed:bg-secondary aria-pressed:text-foreground"
        >
          <Shield />
        </Button>
      </TooltipTrigger>
      <TooltipContent>{safeMode ? "Leave safe mode" : "Safe mode: run only built-in extensions"}</TooltipContent>
    </Tooltip>
  );
}

function MoreMenu() {
  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger asChild>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label="More" className="text-muted-foreground hover:text-foreground data-[state=open]:bg-secondary">
              <Ellipsis />
            </Button>
          </DropdownMenuTrigger>
        </TooltipTrigger>
        <TooltipContent>More</TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end" className="min-w-60">
        <DropdownMenuItem onSelect={() => void checkForUpdates()}>
          <RefreshCw />
          Check for updates
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={openManageSources}>
          <Store />
          Manage sources…
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={() => void installFromFolder()}>
          <FolderInput />
          Install from folder…
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void installFromFile()}>
          <FileArchive />
          Install from file…
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={() => void linkDevFolder()}>
          <FolderSymlink />
          Link development folder…
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void reloadDev()}>
          <RotateCw />
          Reload development extensions
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
