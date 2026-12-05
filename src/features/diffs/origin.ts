import { createContext } from "react";

/** The transcript item whose markdown is rendering, so a diff block in it can be reopened later by reference. */
export interface DiffOrigin {
  itemKey: string;
  text: string;
}

export const DiffOriginContext = createContext<DiffOrigin | null>(null);
