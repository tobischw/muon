import { useState } from "react";
import { Check, Palette, Puzzle } from "lucide-react";
import { NO_MATCHES } from "@/components/search/search";
import { CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import type { PickerKind, PickerRow } from "./picker";

interface ThemePickerProps {
  kind: PickerKind;
  rows: PickerRow[];
  onChoose: (row: PickerRow) => void;
  /** Switches to the other picker: editor themes from color themes, and back. */
  onSwitch: () => void;
  onBrowse: () => void;
}

const GROUPS = [
  { group: null, heading: undefined },
  { group: "light", heading: "Light" },
  { group: "dark", heading: "Dark" },
] as const;

/** The palette as a theme list: arrows or the pointer preview a theme, Enter keeps it, Esc goes back. */
export function ThemePicker({ kind, rows, onChoose, onSwitch, onBrowse }: ThemePickerProps) {
  // Its own search, so text typed for a command doesn't filter the themes.
  const [search, setSearch] = useState("");
  return (
    <>
      <CommandInput value={search} onValueChange={setSearch} placeholder={kind === "colorTheme" ? "Color theme" : "Editor theme"} />
      <CommandList>
        <CommandEmpty>{NO_MATCHES}</CommandEmpty>
        {GROUPS.map(({ group, heading }) => {
          const inGroup = rows.filter((row) => row.group === group);
          if (inGroup.length === 0) return null;
          return (
            <CommandGroup key={heading ?? "top"} heading={heading}>
              {inGroup.map((row) => (
                <CommandItem key={row.value} value={row.value} keywords={[row.label]} onSelect={() => onChoose(row)}>
                  <span className="flex-1 truncate">{row.label}</span>
                  {row.checked && <Check aria-label="Current" />}
                </CommandItem>
              ))}
            </CommandGroup>
          );
        })}
        <CommandGroup>
          <CommandItem value="switch" keywords={[kind === "colorTheme" ? "Editor theme" : "Color theme"]} onSelect={onSwitch}>
            <Palette />
            {kind === "colorTheme" ? "Editor theme…" : "Color theme…"}
          </CommandItem>
          <CommandItem value="browse" keywords={["Browse more themes", "marketplace"]} onSelect={onBrowse}>
            <Puzzle />
            Browse more themes…
          </CommandItem>
        </CommandGroup>
      </CommandList>
    </>
  );
}
