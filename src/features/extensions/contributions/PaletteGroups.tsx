import { useCommandState } from "cmdk";
import { Palette, Puzzle } from "lucide-react";
import { CommandGroup, CommandItem, CommandShortcut } from "@/components/ui/command";
import { checkForUpdates, installFromFile, installFromFolder, linkDevFolder, reloadDev, setSafeMode } from "../actions";
import { iconSource } from "../icons";
import { useExtensions } from "../store";
import { browseContributions, openExtensions, openManageSources } from "../view";
import { selectColorTheme, selectEditorTheme } from "./color-theme";
import { commandLabel, runCommand } from "./commands";
import { useActiveWhenContext } from "./use-when-context";
import { whenHolds } from "./when";

type Run = (action: () => void) => () => void;

/** ⌘K: managing extensions, then what the active ones contribute (commands, color and editor themes). */
export function ExtensionPaletteGroups({ run }: { run: Run }) {
  const safeMode = useExtensions((s) => s.list?.safeMode ?? false);
  const all = useExtensions((s) => s.contributions?.commands);
  const context = useActiveWhenContext();
  const commands = all?.filter((command) => whenHolds(command.when, context));
  const themes = useExtensions((s) => s.contributions?.themes);
  const editorThemes = useExtensions((s) => s.contributions?.editorThemes);
  // The rarer management commands appear once the user types, so the open palette stays short.
  const searching = useCommandState((state) => state.search.trim() !== "");

  return (
    <>
      <CommandGroup heading="Extensions">
        <CommandItem onSelect={run(() => openExtensions({ list: "installed" }))}>
          <Puzzle />
          Extensions: Show installed
          <CommandShortcut>⌘⇧X</CommandShortcut>
        </CommandItem>
        <CommandItem onSelect={run(() => openExtensions({ list: "marketplace", focusSearch: true }))}>Extensions: Search marketplace…</CommandItem>
        <CommandItem onSelect={run(() => browseContributions("externalAgents"))}>Extensions: Browse external agents</CommandItem>
        <CommandItem onSelect={run(() => browseContributions("themes"))}>Extensions: Browse themes</CommandItem>
        <CommandItem onSelect={run(() => browseContributions("skills"))}>Extensions: Browse skills</CommandItem>
        {(searching || safeMode) && (
          <CommandItem onSelect={run(() => void setSafeMode(!safeMode))}>
            {safeMode ? "Extensions: Leave safe mode" : "Extensions: Safe mode (disable all)"}
          </CommandItem>
        )}
        {searching && (
          <>
            <CommandItem onSelect={run(() => void checkForUpdates())}>Extensions: Check for updates</CommandItem>
            <CommandItem onSelect={run(() => void installFromFolder())}>Extensions: Install from folder…</CommandItem>
            <CommandItem onSelect={run(() => void installFromFile())}>Extensions: Install from file…</CommandItem>
            <CommandItem onSelect={run(() => void linkDevFolder())}>Extensions: Link development folder…</CommandItem>
            <CommandItem onSelect={run(() => void reloadDev())}>Extensions: Reload development extensions</CommandItem>
            <CommandItem onSelect={run(openManageSources)}>Extensions: Manage sources…</CommandItem>
          </>
        )}
      </CommandGroup>
      {(commands?.length ?? 0) + (themes?.length ?? 0) + (editorThemes?.length ?? 0) > 0 && (
        <CommandGroup heading="From extensions">
          {commands?.map((command) => {
            const icon = iconSource(command.icon);
            return (
              <CommandItem key={command.id} value={`${commandLabel(command)} ${command.id}`} onSelect={run(() => void runCommand(command))}>
                {icon.kind === "lucide" && <icon.icon />}
                {commandLabel(command)}
              </CommandItem>
            );
          })}
          {themes?.map((theme) => (
            <CommandItem key={theme.id} value={`Color theme: ${theme.title} ${theme.id}`} onSelect={run(() => selectColorTheme(theme.id))}>
              <Palette />
              Color theme: {theme.title}
            </CommandItem>
          ))}
          {editorThemes?.map((theme) => (
            <CommandItem key={theme.id} value={`Editor theme: ${theme.title} ${theme.id}`} onSelect={run(() => selectEditorTheme(theme.id))}>
              <Palette />
              Editor theme: {theme.title}
            </CommandItem>
          ))}
        </CommandGroup>
      )}
    </>
  );
}
