import { useState } from "react";
import { Archive, ArchiveRestore, FileSearch, FolderOpen, FolderPlus, FolderSync, LayoutPanelLeft, Maximize2, MessageSquarePlus, MessagesSquare, Minimize2, Palette, Pin, PinOff, Plus, Repeat, RotateCw, Search, Server, Settings, SquareArrowDownLeft, SquareArrowOutUpRight, UserPlus } from "lucide-react";
import { NO_MATCHES } from "@/components/search/search";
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
import { autoGroupThreads, useFolderAccess } from "@/features/agents/folders-store";
import { openBrowser } from "@/features/browser/open";
import { openTerminal } from "@/features/processes/actions";
import { ExtensionPaletteGroups } from "@/features/extensions/contributions/PaletteGroups";
import { LayoutCommandItems, LayoutProfilesPage } from "@/features/layouts/LayoutPalette";
import { openMultiplayerDialog } from "@/features/multiplayer/dialogs";
import { useOffersSharing } from "@/features/multiplayer/use-people";
import { browseContributions } from "@/features/extensions/view";
import { canPopOutActivePanel, popOutActivePanel } from "@/features/popout/main-window";
import { MOVE_BACK, moveBackToMain } from "@/features/popout/popout-window";
import { isMainWindow } from "@/features/popout/window-mode";
import { openPreferences } from "@/features/preferences";
import { openAddRunner } from "@/features/runners/add-runner-store";
import { openRecurringDialog } from "@/features/schedule/recurring-store";
import { openFolder } from "@/features/projects/open-folder";
import { ThemePicker } from "@/features/themes/ThemePicker";
import { useThemePicker } from "@/features/themes/use-theme-picker";
import { useAgents } from "@/store/agents-store";
import { useUi, type PalettePage } from "@/store/ui";
import { activeFocusMode, findFile, openNewProject, openNewThread, openPanel, resetLayout, searchCode, toggleActiveFocusMode } from "@/features/workspace/open";
import { resetPanelPlaces, usePanelPlaces } from "@/features/workspace/panel-places";
import { paletteLabel, usePanelEntries, type PanelEntry } from "@/features/workspace/panel-entries";
import { PanelEntryIcon } from "@/features/workspace/PanelEntryIcon";
import { useActiveProject, useTabs } from "@/features/workspace/tabs-store";
import { useActiveThreadId } from "@/features/workspace/use-active-thread";
import { useWorkspace } from "@/store/workspace";
import { paletteFilter } from "./threads";
import { ThreadsGroup } from "./ThreadsGroup";

const PAGE_LABELS = {
  commands: { title: "Command palette", description: "Search threads and commands" },
  threads: { title: "Search threads", description: "Search threads in every project" },
  layouts: { title: "Layout profiles", description: "Apply a panel layout to this project" },
  theme: { title: "Theme", description: "Preview a theme; Enter keeps it, Escape goes back" },
};

export function CommandPalette() {
  const open = useUi((s) => s.paletteOpen);
  const setOpen = useUi((s) => s.setPaletteOpen);
  const page = useUi((s) => s.palettePage);
  const openPalette = useUi((s) => s.openPalette);
  const themePage = page === "commands" || page === "threads" || page === "layouts" ? null : page;
  const picker = useThemePicker(themePage);
  const close = () => setOpen(false);

  return (
    <CommandDialog
      open={open}
      onOpenChange={setOpen}
      {...PAGE_LABELS[page === "commands" || page === "threads" || page === "layouts" ? page : "theme"]}
      commandProps={
        page === "commands"
          ? { filter: paletteFilter }
          : page === "threads"
            ? { shouldFilter: false }
            : page === "layouts"
              ? undefined
              : { value: picker.highlighted, onValueChange: picker.highlight }
      }
    >
      {page === "commands" ? (
        <Commands close={close} openPage={openPalette} />
      ) : page === "threads" ? (
        <ThreadSearch close={close} />
      ) : page === "layouts" ? (
        <LayoutProfilesPage close={close} />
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

/** ⌘K's thread search on its own: only threads, matched and ranked by `ThreadsGroup`. */
function ThreadSearch({ close }: { close: () => void }) {
  // Starts empty rather than with whatever was typed on the commands page.
  const [query, setQuery] = useState("");
  const run = (action: () => void) => () => {
    close();
    action();
  };
  return (
    <>
      <CommandInput value={query} onValueChange={setQuery} placeholder="Search threads" />
      <CommandList>
        <CommandEmpty>{NO_MATCHES}</CommandEmpty>
        <ThreadsGroup run={run} />
      </CommandList>
    </>
  );
}

function Commands({ close, openPage }: { close: () => void; openPage: (page: PalettePage) => void }) {
  const projectId = useActiveProject();
  const folders = useFolderAccess(projectId);
  const sharing = useOffersSharing();
  const panels = usePanelEntries();
  const projects = useWorkspace((s) => s.projects);
  const threadId = useActiveThreadId();
  const threadArchived = useAgents((s) => (threadId ? (s.agents[threadId]?.archived ?? null) : null));
  const threadPinned = useAgents((s) => (threadId ? (s.agents[threadId]?.pinned ?? null) : null));

  // Read once per opening: the palette covers the dock, so the front tab can't change meanwhile.
  const file = frontFile();
  const popOut = isMainWindow() && canPopOutActivePanel();
  const focusMode = activeFocusMode();
  const placesRemembered = usePanelPlaces((s) => Object.keys(s.places).length > 0);

  const run = (action: () => void) => () => {
    close();
    action();
  };

  return (
    <>
      <CommandInput placeholder="Search threads and commands" />
      <CommandList>
        <CommandEmpty>{NO_MATCHES}</CommandEmpty>
        <ThreadsGroup run={run} />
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
          {projectId && (
            <CommandItem onSelect={run(() => openRecurringDialog({ kind: "new", projectId }))}>
              <Repeat />
              New recurring schedule…
            </CommandItem>
          )}
          <CommandItem onSelect={run(() => void openFolder())}>
            <FolderOpen />
            Open folder…
          </CommandItem>
          {/* Offered while shared projects are off too: joining turns them on (docs/multiplayer/ux.md §4). */}
          {sharing && (
            <CommandItem onSelect={run(() => openMultiplayerDialog({ kind: "join" }))}>
              <UserPlus />
              Join a project…
            </CommandItem>
          )}
          <CommandItem onSelect={run(openAddRunner)}>
            <Server />
            Add a runner…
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
          <CommandItem onSelect={() => openPage("threads")}>
            <Search />
            Search threads
          </CommandItem>
          {projectId && folders.group && (
            <CommandItem onSelect={run(() => void autoGroupThreads(projectId))}>
              <FolderSync />
              Auto-group threads
            </CommandItem>
          )}
          {panels
            .filter((entry) => projectId || !entry.needsProject)
            .map((entry) => (
              <CommandItem key={entry.key} value={`${paletteLabel(entry)} ${entry.detail ?? ""} ${entry.key}`} onSelect={run(() => openEntry(entry))}>
                <PanelEntryIcon entry={entry} />
                {paletteLabel(entry)}
                {entry.spec.kind === "terminal" && <CommandShortcut>⌃`</CommandShortcut>}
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
          <CommandItem onSelect={() => openPage("colorTheme")}>
            <Palette />
            Color theme…
            <CommandShortcut>⌘K ⌘T</CommandShortcut>
          </CommandItem>
          <CommandItem onSelect={() => openPage("editorTheme")}>
            <Palette />
            Editor theme…
          </CommandItem>
          <CommandItem onSelect={run(resetLayout)}>
            <LayoutPanelLeft />
            Reset layout
          </CommandItem>
          {placesRemembered && (
            <CommandItem onSelect={run(resetPanelPlaces)}>
              <LayoutPanelLeft />
              Reset panel places
            </CommandItem>
          )}
          {focusMode !== undefined && (
            <CommandItem value={`${focusMode ? "exit " : ""}focus mode maximize panel`} onSelect={run(toggleActiveFocusMode)}>
              {focusMode ? <Minimize2 /> : <Maximize2 />}
              {focusMode ? "Exit focus mode" : "Focus mode"}
            </CommandItem>
          )}
          {popOut && (
            <CommandItem onSelect={run(popOutActivePanel)}>
              <SquareArrowOutUpRight />
              Move panel to new window
            </CommandItem>
          )}
          {!isMainWindow() && (
            <CommandItem onSelect={run(moveBackToMain)}>
              <SquareArrowDownLeft />
              {MOVE_BACK}
            </CommandItem>
          )}
          <LayoutCommandItems run={run} openLayouts={() => openPage("layouts")} />
        </CommandGroup>
        {/* Reloads only the UI: the engine keeps running, and the reloaded window catches up from it. */}
        <CommandGroup heading="Developer">
          <CommandItem value="developer reload window ui webview" onSelect={run(() => window.location.reload())}>
            <RotateCw />
            Reload window
          </CommandItem>
        </CommandGroup>
        <ExtensionPaletteGroups run={run} />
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

/** Opens what an entry shows; the browser and the terminal open a new one each time. */
function openEntry(entry: PanelEntry): void {
  if (entry.spec.kind === "browser") openBrowser();
  else if (entry.spec.kind === "terminal") openTerminal();
  else openPanel(entry.spec);
}
