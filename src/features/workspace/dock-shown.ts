import { createContext } from "react";

/**
 * False inside a dock kept mounted behind another top-level tab (see `kept-tabs`). Costly views
 * stop following live updates there, and catch up when it's shown again.
 */
export const DockShownContext = createContext(true);
