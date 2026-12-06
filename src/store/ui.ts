// App overlays, plus the stable entry point for opening files from anywhere.
import { create } from "zustand";
import { openFile } from "@/features/workspace/open";
import type { PickerKind } from "@/features/themes/picker";
import type { FileTarget } from "@/features/workspace/panels";

export type { FileTarget };

/** What ⌘K shows: commands, thread search, layout profiles, or one of the quick theme pickers. */
export type PalettePage = "commands" | "threads" | "layouts" | PickerKind;

interface UiStore {
  paletteOpen: boolean;
  palettePage: PalettePage;
  /** Closing always returns the palette to its commands. */
  setPaletteOpen: (open: boolean) => void;
  /** Opens the palette at `page`, or switches the open palette to it. */
  openPalette: (page: PalettePage) => void;
  /** Opens a file of the active thread's worktree in a dock panel, optionally at a line. */
  openFile: (path: string, options?: { keep?: boolean; target?: FileTarget }) => void;
}

export const useUi = create<UiStore>((set) => ({
  paletteOpen: false,
  palettePage: "commands",
  setPaletteOpen: (open) => set(open ? { paletteOpen: true } : { paletteOpen: false, palettePage: "commands" }),
  openPalette: (page) => set({ paletteOpen: true, palettePage: page }),
  openFile: (path, options) => openFile(path, options),
}));
