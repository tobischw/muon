import { Check } from "lucide-react";
import { DropdownMenu } from "radix-ui";
import type { ReactNode } from "react";
import { openPreferencesAt } from "@/features/preferences/host";
import { PROVIDERS } from "./model";
import { needsKeyText, type ProfileOption } from "./profiles";

interface ModelProfileMenuProps {
  options: ProfileOption[];
  value: string;
  onChange: (id: string) => void;
  align?: "start" | "end";
  /** The trigger: one element, given the menu's trigger props. */
  children: ReactNode;
}

/** Picks a model profile. One that needs a key can't be picked; it opens Settings → Providers instead. */
export function ModelProfileMenu({ options, value, onChange, align = "end", children }: ModelProfileMenuProps) {
  return (
    <DropdownMenu.Root modal={false}>
      <DropdownMenu.Trigger asChild>{children}</DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          align={align}
          sideOffset={4}
          className="z-50 max-h-(--radix-dropdown-menu-content-available-height) w-96 overflow-y-auto rounded-lg border bg-popover p-1 text-popover-foreground shadow-md"
        >
          <DropdownMenu.RadioGroup value={value} onValueChange={onChange}>
            {options.map((o) =>
              o.needsKeys.length > 0 ? (
                <DropdownMenu.Item
                  key={o.id}
                  onSelect={() => openPreferencesAt(PROVIDERS, o.needsKeys[0].id)}
                  className="flex cursor-default flex-col rounded-md py-1.5 pr-2 pl-8 outline-hidden select-none focus:bg-accent"
                >
                  <span className="text-sm text-muted-foreground">{o.title}</span>
                  <span className="text-xs text-muted-foreground">{needsKeyText(o.needsKeys.map((p) => p.name))} · Add it in Settings</span>
                </DropdownMenu.Item>
              ) : (
                <DropdownMenu.RadioItem
                  key={o.id}
                  value={o.id}
                  className="relative flex cursor-default flex-col rounded-md py-1.5 pr-2 pl-8 outline-hidden select-none focus:bg-accent"
                >
                  <DropdownMenu.ItemIndicator className="absolute top-2 left-2.5">
                    <Check className="size-3.5" />
                  </DropdownMenu.ItemIndicator>
                  <span className="text-sm">{o.title}</span>
                  {o.detail && <span className="text-xs text-muted-foreground">{o.detail}</span>}
                </DropdownMenu.RadioItem>
              ),
            )}
          </DropdownMenu.RadioGroup>
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}
