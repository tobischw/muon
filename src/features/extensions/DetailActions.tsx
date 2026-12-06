import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { ExtensionSummary, MarketplaceDetail, MarketplaceSourceSummary } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { setEnabled, uninstall } from "./actions";
import { installExtension } from "./install";
import { InstallProgressBar } from "./InstallProgressBar";
import { isBundled, isEnabled, otherInstallableVersions } from "./model";
import { useExtensions } from "./store";

interface DetailActionsProps {
  id: string;
  installed: ExtensionSummary | null;
  market: MarketplaceDetail | null;
  /** The marketplace source to install from. */
  source: string | null;
  publisher: string;
}

/** The header's buttons: Install or Update, Enable or Disable (globally or here), Uninstall. */
export function DetailActions({ id, installed, market, source, publisher }: DetailActionsProps) {
  const progress = useExtensions((s) => s.installs[id]);
  const hasProject = useExtensions((s) => s.projectId !== null);
  const sources = useExtensions((s) => s.sources);
  if (progress) return <InstallProgressBar progress={progress} />;

  const install = (version: string | null, from: string | null = source) =>
    void installExtension({ kind: "marketplace", id, source: from, version }, publisher);
  const otherVersions = market ? otherInstallableVersions(market.versions, installed?.version ?? market.latest) : [];
  const versionItems = otherVersions.length > 0 && <VersionItems versions={otherVersions} onInstall={install} />;

  if (!installed) {
    const alsoIn = market?.alsoIn ?? [];
    return (
      <SplitButton label="Install" menuLabel="Install options" onClick={() => install(null)} disabled={!market?.compatible}>
        {versionItems}
        {alsoIn.length > 0 && <SourceItems ids={alsoIn} sources={sources} separated={Boolean(versionItems)} onInstall={(other) => install(null, other)} />}
      </SplitButton>
    );
  }

  const enabled = installed.enabledGlobally;
  const enabledHere = isEnabled(installed);
  return (
    <div className="flex items-center gap-2">
      {installed.update && <Button onClick={() => install(null)}>Update to {installed.update.version}</Button>}
      <SplitButton label={enabled ? "Disable" : "Enable"} menuLabel="More" variant="outline" onClick={() => void setEnabled(installed, !enabled, false)}>
        {hasProject && (
          <DropdownMenuItem onSelect={() => void setEnabled(installed, !enabledHere, true)}>
            {enabledHere ? "Disable for this project" : "Enable for this project"}
          </DropdownMenuItem>
        )}
        {hasProject && versionItems && <DropdownMenuSeparator />}
        {versionItems}
      </SplitButton>
      {installed.byOrganization ? (
        <span className="text-sm text-muted-foreground">Installed by your organization</span>
      ) : (
        !isBundled(installed) && (
          <Button variant="ghost" className="text-muted-foreground" onClick={() => void uninstall(installed)}>
            Uninstall
          </Button>
        )
      )}
    </div>
  );
}

function VersionItems({ versions, onInstall }: { versions: string[]; onInstall: (version: string) => void }) {
  return (
    <>
      <DropdownMenuLabel className="text-xs text-muted-foreground">Install another version</DropdownMenuLabel>
      {versions.map((version) => (
        <DropdownMenuItem key={version} onSelect={() => onInstall(version)}>
          {version}
        </DropdownMenuItem>
      ))}
    </>
  );
}

interface SourceItemsProps {
  ids: string[];
  sources: MarketplaceSourceSummary[];
  separated: boolean;
  onInstall: (source: string) => void;
}

function SourceItems({ ids, sources, separated, onInstall }: SourceItemsProps) {
  return (
    <>
      {separated && <DropdownMenuSeparator />}
      <DropdownMenuLabel className="text-xs text-muted-foreground">Install from</DropdownMenuLabel>
      {ids.map((id) => (
        <DropdownMenuItem key={id} onSelect={() => onInstall(id)}>
          {sources.find((s) => s.id === id)?.name ?? id}
        </DropdownMenuItem>
      ))}
    </>
  );
}

interface SplitButtonProps {
  label: string;
  /** The chevron's accessible name. */
  menuLabel: string;
  onClick: () => void;
  variant?: "default" | "outline";
  disabled?: boolean;
  /** Menu items; when all are empty, the chevron is left out. */
  children: ReactNode[];
}

function SplitButton({ label, menuLabel, onClick, variant = "default", disabled, children }: SplitButtonProps) {
  const hasMenu = children.some(Boolean);
  return (
    <div className="flex">
      <Button variant={variant} onClick={onClick} disabled={disabled} className={hasMenu ? "rounded-r-none" : undefined}>
        {label}
      </Button>
      {hasMenu && (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant={variant} size="icon" aria-label={menuLabel} className={cn("w-8 rounded-l-none", variant === "outline" ? "border-l-0" : "ml-px")}>
              <ChevronDown />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="min-w-52">
            {children}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </div>
  );
}
