import { LayoutPanelLeft, Undo2 } from "lucide-react";
import { NO_MATCHES } from "@/components/search/search";
import { CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { useExtensions } from "@/features/extensions/store";
import { activeDock } from "@/features/workspace/dock-registry";
import type { LayoutProfileContribution } from "@/lib/protocol";
import { applyLayoutSpec, applyOffer, canUndoLayout, undoLayout } from "./actions";
import { LayoutGlyph } from "./LayoutGlyph";
import { profileKey } from "./offer";
import { useLayoutOffer } from "./use-offer";

const NO_PROFILES: LayoutProfileContribution[] = [];

/** ⌘K's layout commands, among its actions: the offer, every profile, and Undo layout. */
export function LayoutCommandItems({ run, openLayouts }: { run: (action: () => void) => () => void; openLayouts: () => void }) {
  // Read once per opening: the palette covers the dock, so it can't change meanwhile.
  const dock = activeDock();
  const offer = useLayoutOffer(dock?.api ?? null, dock?.tabId ?? null);
  if (!dock) return null;
  const { tabId } = dock;
  return (
    <>
      {offer && (
        <CommandItem value={`apply suggested layout ${offer.title}`} onSelect={run(() => applyOffer(tabId, offer))}>
          <LayoutGlyph spec={offer.spec} />
          Apply suggested layout
          <span className="truncate text-xs text-muted-foreground">{offer.title}</span>
        </CommandItem>
      )}
      <CommandItem value="layout profiles" onSelect={openLayouts}>
        <LayoutPanelLeft />
        Layout profiles…
      </CommandItem>
      {canUndoLayout(tabId) && (
        <CommandItem value="undo layout" onSelect={run(() => undoLayout(tabId))}>
          <Undo2 />
          Undo layout
        </CommandItem>
      )}
    </>
  );
}

/** ⌘K → Layout profiles…: every contributed profile, applied to the tab in front. */
export function LayoutProfilesPage({ close }: { close: () => void }) {
  const profiles = useExtensions((s) => s.contributions?.layoutProfiles ?? NO_PROFILES);
  const tabId = activeDock()?.tabId ?? null;
  return (
    <>
      <CommandInput placeholder="Search layout profiles" />
      <CommandList>
        <CommandEmpty>{NO_MATCHES}</CommandEmpty>
        <CommandGroup heading="Layout profiles">
          {profiles.map((profile) => (
            <CommandItem
              key={profile.id}
              value={`${profile.title} ${profile.description} ${profile.id}`}
              disabled={!tabId}
              onSelect={() => {
                close();
                if (tabId) applyLayoutSpec(tabId, profile.spec, profile.title, { offerKey: profileKey(profile.id), shareable: true });
              }}
            >
              <LayoutGlyph spec={profile.spec} />
              {profile.title}
              <span className="truncate text-xs text-muted-foreground">{profile.description}</span>
            </CommandItem>
          ))}
        </CommandGroup>
      </CommandList>
    </>
  );
}
