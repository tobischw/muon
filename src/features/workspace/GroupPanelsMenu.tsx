import { Check, PanelsTopLeft } from "lucide-react";
import type { IDockviewHeaderActionsProps } from "dockview-react";
import { AgentActions } from "@/features/chat/AgentActions";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { LayoutMenuFooter, LayoutOfferItems } from "@/features/layouts/LayoutMenuItems";
import { useGroupOffer } from "@/features/layouts/use-offer";
import { useActiveParams } from "./group-active-params";
import { usePanelEntries } from "./panel-entries";
import { PanelEntryIcon } from "./PanelEntryIcon";
import { findPanel, placePanelInGroup } from "./placement";

/**
 * The end of each group's tab strip: the active agent's actions, when an agent tab is in front,
 * then a menu that shows a standalone or extension panel in this group (open ones are checked).
 * On the group with the thread, the menu also holds layouts, and a dot marks a suggested one.
 */
export function GroupPanelsMenu({ containerApi, group }: IDockviewHeaderActionsProps) {
  const active = useActiveParams(group);
  const entries = usePanelEntries();
  const { tabId, offer } = useGroupOffer(containerApi, group);
  return (
    <div className="flex h-full items-center gap-0.5 px-1.5">
      {active?.kind === "agent" && <AgentActions agentId={active.agentId} />}
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label="Show panel"
          title={offer ? "Show panel, or apply a suggested layout" : "Show panel"}
          className="grid size-6 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <span className="relative">
            <PanelsTopLeft className="size-3.5" />
            {offer && <span aria-hidden data-testid="layout-offer-dot" className="absolute -top-0.5 -right-0.5 size-1.5 rounded-full bg-foreground ring-1 ring-background" />}
          </span>
        </DropdownMenuTrigger>
        {/* Content mounts on open, so the check marks reflect the dock as it is then. */}
        <DropdownMenuContent align="end" className={offer ? "w-64" : "w-44"}>
          {tabId && offer && <LayoutOfferItems tabId={tabId} offer={offer} />}
          {entries.map((entry) => (
            <DropdownMenuItem key={entry.key} onSelect={() => placePanelInGroup(containerApi, entry.spec, group)}>
              <PanelEntryIcon entry={entry} />
              <span className="truncate">{entry.title}</span>
              {entry.detail && <span className="truncate text-xs text-muted-foreground">{entry.detail}</span>}
              <Check className={findPanel(containerApi, entry.spec) ? "ml-auto shrink-0 text-foreground" : "invisible ml-auto shrink-0"} />
            </DropdownMenuItem>
          ))}
          {tabId && <LayoutMenuFooter tabId={tabId} />}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}
