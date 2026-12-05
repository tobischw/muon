import { createContext } from "react";

export type VisibilityListener = (visible: boolean) => void;
export type SubscribeVisibility = (listener: VisibilityListener) => () => void;

/**
 * Lets a component inside a dock panel subscribe to show and hide transitions.
 * Null outside a dock panel.
 */
export const PanelVisibilityContext = createContext<SubscribeVisibility | null>(null);
