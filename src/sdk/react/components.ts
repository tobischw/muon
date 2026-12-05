// Everything react.js exports: Muon's own components, plus the React it is bundled with, so an
// extension renders them with the same copy (two Reacts on one page break hooks).
import * as React from "react";

export { React };
export {
  Children,
  Component,
  Fragment,
  PureComponent,
  StrictMode,
  Suspense,
  cloneElement,
  createContext,
  createElement,
  createRef,
  forwardRef,
  isValidElement,
  lazy,
  memo,
  startTransition,
  use,
  useActionState,
  useCallback,
  useContext,
  useDebugValue,
  useDeferredValue,
  useEffect,
  useId,
  useImperativeHandle,
  useInsertionEffect,
  useLayoutEffect,
  useMemo,
  useOptimistic,
  useReducer,
  useRef,
  useState,
  useSyncExternalStore,
  useTransition,
  version,
} from "react";
export { jsx, jsxs } from "react/jsx-runtime";
export { createPortal, flushSync } from "react-dom";
export { createRoot, hydrateRoot } from "react-dom/client";

export * from "@/components/ui/button";
export * from "@/components/ui/button-variants";
export * from "@/components/ui/command";
export * from "@/components/ui/context-menu";
export * from "@/components/ui/dialog";
export * from "@/components/ui/dropdown-menu";
export * from "@/components/ui/input";
export * from "@/components/ui/popover";
export * from "@/components/ui/scroll-area";
export * from "@/components/ui/tabs";
export * from "@/components/ui/tabs-variants";
export * from "@/components/ui/textarea";
export * from "@/components/ui/tooltip";
export { StatusGlyph } from "@/features/agents/StatusGlyph";
export { CodeView, type CodeViewProps } from "./CodeView";
export { Markdown } from "./Markdown";
