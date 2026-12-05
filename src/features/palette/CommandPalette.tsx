import { Archive, ArchiveRestore, FileSearch, FolderOpen, FolderPlus, FolderSync, LayoutPanelLeft, MessageSquarePlus, MessagesSquare, Palette, Pin, PinOff, Plus, Search, Settings } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import {
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandShortcut,
} from "@/components/ui/command";
import { archiveThread, pinThread } from "@/features/chat/actions";
import { chatAboutFile, frontFile } from "@/features/file-chat/actions";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { autoGroupThreads } from "@/features/agents/folders-store";
import { ExtensionPaletteGroups } from "@/features/extensions/contributions/PaletteGroups";
import { browseContributions } from "@/features/extensions/view";
import { openPreferences } from "@/features/preferences";
import { openFolder } from "@/features/projects/open-folder";
import type { PickerKind } from "@/features/themes/picker";
import { ThemePicker } from "@/features/themes/ThemePicker";
import { useThemePicker } from "@/features/themes/use-theme-picker";
import { useAgents } from "@/store/agents-store";
import { useUi } from "@/store/ui";
import { findFile, openAgent, openNewProject, openNewThread, openPanel, resetLayout, searchCode, searchThreadsPanel } from "@/features/workspace/open";
import { usePanelEntries } from "@/features/workspace/panel-entries";
import { PanelEntryIcon } from "@/features/workspace/PanelEntryIcon";
import { useActiveProject, useTabs } from "@/features/workspace/tabs-store";
import { useActiveThreadId } from "@/features/workspace/use-active-thread";
import { useWorkspace } from "@/store/workspace";

export function CommandPalette() {
  const open = useUi((s) => s.paletteOpen);
  const setOpen = useUi((s) => s.setPaletteOpen);
  const page = useUi((s) => s.palettePage);
  const openPalette = useUi((s) => s.openPalette);
  const picker = useThemePicker(page === "commands" ? null : page);

  return (
    <CommandDialog
      open={open}
      onOpenChange={setOpen}
      title={page === "commands" ? "Command palette" : "Theme"}
      description={page === "commands" ? "Search agents and commands" : "Preview a theme; Enter keeps it, Escape goes back"}
      commandProps={page === "commands" ? undefined : { value: picker.highlighted, onValueChange: picker.highlight }}
    >
      {page === "commands" ? (
        <Commands close={() => setOpen(false)} openPicker={openPalette} />
      ) : (
        <ThemePicker
          kind={page}
          rows={picker.rows}
          onChoose={(row) => {
            picker.choose(row);
            setOpen(false);
          }}
          onSwitch={() => openPalette(page === "colorTheme" ? "editorTheme" : "colorTheme")}
          onBrowse={() => {
            setOpen(false);
            browseContributions(page === "colorTheme" ? "themes" : "editorThemes");
          }}
        />
      )}
    </CommandDialog>
  );
}

function Commands({ close, openPicker }: { close: () => void; openPicker: (kind: PickerKind) => void }) {
  const projectId = useActiveProject();
  const panels = usePanelEntries();
  const projects = useWorkspace((s) => s.projects);
  const threadId = useActiveThreadId();
  const threadArchived = useAgents((s) => (threadId ? (s.agents[threadId]?.archived ?? null) : null));
  const threadPinned = useAgents((s) => (threadId ? (s.agents[threadId]?.pinned ?? null) : null));
  const agents = useAgents(
    useShallow((s) =>
      Object.values(s.agents)
        .filter((a) => a.info.projectId === projectId)
        .sort((a, b) => b.info.createdAt - a.info.createdAt),
    ),
  );

  // Read once per opening: the palette covers the dock, so the front tab can't change meanwhile.
  const file = frontFile();

  const run = (action: () => void) => () => {
    close();
    action();
  };

  return (
    <>
      <CommandInput placeholder="Search agents and commands…" />
      <CommandList>
        <CommandEmpty>Nothing found.</CommandEmpty>
        <CommandGroup heading="Actions">
          <CommandItem onSelect={run(openNewThread)}>
            <Plus />
            New thread
            <CommandShortcut>⌘N</CommandShortcut>
          </CommandItem>
          <CommandItem onSelect={run(openNewProject)}>
            <FolderPlus />
            New project from prompt…
          </CommandItem>
          <CommandItem onSelect={run(() => void openFolder())}>
            <FolderOpen />
            Open folder…
          </CommandItem>
          <CommandItem onSelect={run(openPreferences)}>
            <Settings />
            Settings
            <CommandShortcut>⌘,</CommandShortcut>
          </CommandItem>
          {file && (
            <>
              <CommandItem onSelect={run(() => chatAboutFile(file.agentId, file.path, "newThread"))}>
                <MessageSquarePlus />
                Chat about this file
              </CommandItem>
              <CommandItem onSelect={run(() => chatAboutFile(file.agentId, file.path, "thread"))}>
                <MessagesSquare />
                Ask this thread about this file
              </CommandItem>
            </>
          )}
          <CommandItem onSelect={run(findFile)}>
            <FileSearch />
            Go to file
            <CommandShortcut>⌘P</CommandShortcut>
          </CommandItem>
          <CommandItem onSelect={run(searchCode)}>
            <Search />
            Search code
            <CommandShortcut>⌘⇧F</CommandShortcut>
          </CommandItem>
          <CommandItem onSelect={run(searchThreadsPanel)}>
            <Search />
            Search threads
          </CommandItem>
          {projectId && (
            <CommandItem onSelect={run(() => void autoGroupThreads(projectId))}>
              <FolderSync />
              Auto-group threads
            </CommandItem>
          )}
          {panels
            .filter((entry) => projectId || !entry.needsProject)
            .map((entry) => (
              <CommandItem key={entry.key} value={`Show ${entry.title} ${entry.detail ?? ""} ${entry.key}`} onSelect={run(() => openPanel(entry.spec))}>
                <PanelEntryIcon entry={entry} />
                Show {entry.title}
                {entry.detail && <span className="truncate text-xs text-muted-foreground">{entry.detail}</span>}
              </CommandItem>
            ))}
          {threadId && threadPinned !== null && (
            <CommandItem onSelect={run(() => void pinThread(threadId, !threadPinned))}>
              {threadPinned ? <PinOff /> : <Pin />}
              {threadPinned ? "Unpin thread" : "Pin thread"}
            </CommandItem>
          )}
          {threadId && threadArchived !== null && (
            <CommandItem onSelect={run(() => void archiveThread(threadId, !threadArchived))}>
              {threadArchived ? <ArchiveRestore /> : <Archive />}
              {threadArchived ? "Reopen thread" : "Move thread to Done"}
            </CommandItem>
          )}
          <CommandItem onSelect={() => openPicker("colorTheme")}>
            <Palette />
            Color theme…
            <CommandShortcut>⌘K ⌘T</CommandShortcut>
          </CommandItem>
          <CommandItem onSelect={() => openPicker("editorTheme")}>
            <Palette />
            Editor theme…
          </CommandItem>
          <CommandItem onSelect={run(resetLayout)}>
            <LayoutPanelLeft />
            Reset layout
          </CommandItem>
        </CommandGroup>
        <ExtensionPaletteGroups run={run} />
        {agents.length > 0 && (
          <CommandGroup heading="Agents">
            {agents.map((a) => (
              <CommandItem key={a.info.id} value={`${a.info.title} ${a.info.id}`} onSelect={run(() => openAgent(a.info.id))}>
                <StatusGlyph status={a.status} agentColor={a.info.color} />
                <span className="truncate">{a.info.title}</span>
              </CommandItem>
            ))}
          </CommandGroup>
        )}
        {projects.length > 0 && (
          <CommandGroup heading="Projects">
            {projects.map((p) => (
              <CommandItem
                key={p.id}
                value={`project ${p.name} ${p.path}`}
                onSelect={run(() => useTabs.getState().openProject(p.id))}
              >
                {p.name}
                <span className="truncate text-xs text-muted-foreground">{p.path}</span>
              </CommandItem>
            ))}
          </CommandGroup>
        )}
      </CommandList>
    </>
  );
}
