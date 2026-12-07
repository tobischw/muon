/**
 * Muon extension SDK: react.js, Muon's own React components, bundled with React 19.
 *
 *   import { Button, Markdown, StatusGlyph, createRoot, createElement as h } from "muon-ext://localhost/_sdk/react.js";
 *   createRoot(document.getElementById("root")!).render(h(Button, { variant: "outline" }, "Run"));
 *
 * Use the React that react.js re-exports (React, the hooks, createRoot, jsx); a second copy
 * on the page breaks hooks. With a bundler, mark the SDK URL external and alias `react`,
 * `react-dom/client` and `react/jsx-runtime` to it, or map them in an import map:
 *
 *   <script type="importmap">{ "imports": { "react": "muon-ext://localhost/_sdk/react.js",
 *     "react/jsx-runtime": "muon-ext://localhost/_sdk/react.js",
 *     "react-dom/client": "muon-ext://localhost/_sdk/react.js" } }</script>
 *
 * The components carry their styles: react.js adds them to the page (and links muon.css if
 * it's missing). Props follow shadcn/ui and Radix; these declarations list the common ones
 * and need @types/react. Types are checked against the real components when Muon builds.
 */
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

type Component<P> = (props: P) => React.JSX.Element;
type Side = "top" | "right" | "bottom" | "left";
type Direction = "ltr" | "rtl";
type Div = React.ComponentProps<"div">;
type ButtonEl = React.ComponentProps<"button">;
type Span = React.ComponentProps<"span">;

interface AsChild {
  /** Render the child element instead, merging props onto it (Radix Slot). */
  asChild?: boolean;
}
interface Dismissable {
  onEscapeKeyDown?: (event: KeyboardEvent) => void;
  onPointerDownOutside?: (event: CustomEvent<{ originalEvent: PointerEvent }>) => void;
  onFocusOutside?: (event: CustomEvent<{ originalEvent: FocusEvent }>) => void;
  onInteractOutside?: (event: CustomEvent<{ originalEvent: PointerEvent | FocusEvent }>) => void;
}
interface Positioned {
  sideOffset?: number;
  alignOffset?: number;
  avoidCollisions?: boolean;
  collisionPadding?: number | Partial<Record<Side, number>>;
}
interface Sided extends Positioned {
  side?: Side;
  align?: "start" | "center" | "end";
}
interface OpenState {
  children?: React.ReactNode;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
}
/** An extra class for the class-name helpers (class-variance-authority). */
type ClassName = { className: string } | { className?: undefined };
interface PortalProps {
  children?: React.ReactNode;
  container?: Element | DocumentFragment | null;
  forceMount?: true;
}

// Button (components/ui/button.tsx)
export type ButtonVariant = "default" | "destructive" | "outline" | "secondary" | "ghost" | "link";
export type ButtonSize = "default" | "xs" | "sm" | "lg" | "icon" | "icon-xs" | "icon-sm" | "icon-lg";
export type ButtonProps = ButtonEl & AsChild & { variant?: ButtonVariant | null; size?: ButtonSize | null };
export declare const Button: Component<ButtonProps>;
/** The button's class names, for styling another element as a button. */
export declare function buttonVariants(props?: { variant?: ButtonVariant | null; size?: ButtonSize | null } & ClassName): string;

// Fields
export declare const Input: Component<React.ComponentProps<"input">>;
export declare const Textarea: Component<React.ComponentProps<"textarea">>;

// Dialog
type DialogRootProps = OpenState & {
  /** Radix's modal mode, which also locks the page's scrolling. Off by default: a backdrop covers
      the page, focus stays in the dialog, and Esc or a click on the backdrop closes it. */
  modal?: boolean;
};
type DialogContentProps = Div &
  AsChild &
  Dismissable & {
    showCloseButton?: boolean;
    forceMount?: true;
    onOpenAutoFocus?: (event: Event) => void;
    onCloseAutoFocus?: (event: Event) => void;
  };
export declare const Dialog: Component<DialogRootProps>;
export declare const DialogTrigger: Component<ButtonEl & AsChild>;
export declare const DialogPortal: Component<PortalProps>;
export declare const DialogClose: Component<ButtonEl & AsChild>;
export declare const DialogOverlay: Component<Div & AsChild & { forceMount?: true }>;
export declare const DialogContent: Component<DialogContentProps>;
export declare const DialogHeader: Component<Div>;
export declare const DialogFooter: Component<Div & { showCloseButton?: boolean }>;
export declare const DialogTitle: Component<React.ComponentProps<"h2"> & AsChild>;
export declare const DialogDescription: Component<React.ComponentProps<"p"> & AsChild>;

// Menus: dropdown and context menus share their item types.
type MenuItemBase = Omit<Div, "onSelect"> & AsChild & { disabled?: boolean; textValue?: string; onSelect?: (event: Event) => void };
type MenuItemProps = MenuItemBase & { inset?: boolean; variant?: "default" | "destructive" };
type MenuCheckboxItemProps = MenuItemBase & { checked?: boolean | "indeterminate"; onCheckedChange?: (checked: boolean) => void };
type MenuRadioGroupProps = Div & AsChild & { value?: string; onValueChange?: (value: string) => void };
type MenuRadioItemProps = MenuItemBase & { value: string };
type MenuLabelProps = Div & AsChild & { inset?: boolean };
type MenuSubProps = OpenState;
type MenuSubTriggerProps = Div & AsChild & { disabled?: boolean; textValue?: string; inset?: boolean };
type MenuSubContentProps = Div & AsChild & Dismissable & Positioned & { loop?: boolean; forceMount?: true };
type MenuContentBase = Div & AsChild & Dismissable & Positioned & { loop?: boolean; forceMount?: true; onCloseAutoFocus?: (event: Event) => void };

export declare const DropdownMenu: Component<OpenState & { dir?: Direction; modal?: boolean }>;
export declare const DropdownMenuPortal: Component<PortalProps>;
export declare const DropdownMenuTrigger: Component<ButtonEl & AsChild>;
export declare const DropdownMenuContent: Component<MenuContentBase & Sided>;
export declare const DropdownMenuGroup: Component<Div & AsChild>;
export declare const DropdownMenuLabel: Component<MenuLabelProps>;
export declare const DropdownMenuItem: Component<MenuItemProps>;
export declare const DropdownMenuCheckboxItem: Component<MenuCheckboxItemProps>;
export declare const DropdownMenuRadioGroup: Component<MenuRadioGroupProps>;
export declare const DropdownMenuRadioItem: Component<MenuRadioItemProps>;
export declare const DropdownMenuSeparator: Component<Div & AsChild>;
export declare const DropdownMenuShortcut: Component<Span>;
export declare const DropdownMenuSub: Component<MenuSubProps>;
export declare const DropdownMenuSubTrigger: Component<MenuSubTriggerProps>;
export declare const DropdownMenuSubContent: Component<MenuSubContentProps>;

export declare const ContextMenu: Component<{ children?: React.ReactNode; onOpenChange?: (open: boolean) => void; dir?: Direction; modal?: boolean }>;
export declare const ContextMenuTrigger: Component<Span & AsChild & { disabled?: boolean }>;
export declare const ContextMenuContent: Component<MenuContentBase>;
export declare const ContextMenuItem: Component<MenuItemProps>;
export declare const ContextMenuCheckboxItem: Component<MenuCheckboxItemProps>;
export declare const ContextMenuRadioItem: Component<MenuRadioItemProps>;
export declare const ContextMenuLabel: Component<MenuLabelProps>;
export declare const ContextMenuSeparator: Component<Div & AsChild>;
export declare const ContextMenuShortcut: Component<Span>;
export declare const ContextMenuGroup: Component<Div & AsChild>;
export declare const ContextMenuPortal: Component<PortalProps>;
export declare const ContextMenuSub: Component<MenuSubProps>;
export declare const ContextMenuSubContent: Component<MenuSubContentProps>;
export declare const ContextMenuSubTrigger: Component<MenuSubTriggerProps>;
export declare const ContextMenuRadioGroup: Component<MenuRadioGroupProps>;

// Command palette (cmdk)
type CommandProps = Omit<Div, "onChange" | "defaultValue"> & {
  label?: string;
  shouldFilter?: boolean;
  filter?: (value: string, search: string, keywords?: string[]) => number;
  defaultValue?: string;
  value?: string;
  onValueChange?: (value: string) => void;
  loop?: boolean;
  disablePointerSelection?: boolean;
  vimBindings?: boolean;
};
export declare const Command: Component<CommandProps>;
export declare const CommandDialog: Component<
  DialogRootProps & { title?: string; description?: string; className?: string; showCloseButton?: boolean }
>;
export declare const CommandInput: Component<
  Omit<React.ComponentProps<"input">, "value" | "onChange" | "type"> & { value?: string; onValueChange?: (search: string) => void }
>;
export declare const CommandList: Component<Div & { label?: string }>;
export declare const CommandEmpty: Component<Div>;
export declare const CommandGroup: Component<Omit<Div, "heading" | "value"> & { heading?: React.ReactNode; value?: string; forceMount?: boolean }>;
export declare const CommandItem: Component<
  Omit<Div, "disabled" | "onSelect" | "value"> & {
    disabled?: boolean;
    onSelect?: (value: string) => void;
    value?: string;
    keywords?: string[];
    forceMount?: boolean;
  }
>;
export declare const CommandShortcut: Component<Span>;
export declare const CommandSeparator: Component<Div & { alwaysRender?: boolean }>;

// Popover
export declare const Popover: Component<OpenState & { modal?: boolean }>;
export declare const PopoverTrigger: Component<ButtonEl & AsChild>;
export declare const PopoverContent: Component<
  Div & AsChild & Dismissable & Sided & { forceMount?: true; onOpenAutoFocus?: (event: Event) => void; onCloseAutoFocus?: (event: Event) => void }
>;
export declare const PopoverAnchor: Component<Div & AsChild>;
export declare const PopoverHeader: Component<Div>;
export declare const PopoverTitle: Component<React.ComponentProps<"h2">>;
export declare const PopoverDescription: Component<React.ComponentProps<"p">>;

// Scroll area
export declare const ScrollArea: Component<
  Omit<Div, "dir"> & AsChild & { type?: "auto" | "always" | "scroll" | "hover"; scrollHideDelay?: number; dir?: Direction }
>;
export declare const ScrollBar: Component<Div & AsChild & { orientation?: "vertical" | "horizontal"; forceMount?: true }>;

// Tabs
export type TabsListVariant = "default" | "line";
export declare const Tabs: Component<
  Omit<Div, "dir" | "defaultValue"> &
    AsChild & {
      value?: string;
      defaultValue?: string;
      onValueChange?: (value: string) => void;
      orientation?: "horizontal" | "vertical";
      dir?: Direction;
      activationMode?: "automatic" | "manual";
    }
>;
export declare const TabsList: Component<Div & AsChild & { loop?: boolean; variant?: TabsListVariant | null }>;
export declare const TabsTrigger: Component<ButtonEl & AsChild & { value: string }>;
export declare const TabsContent: Component<Div & AsChild & { value: string; forceMount?: true }>;
export declare function tabsListVariants(props?: { variant?: TabsListVariant | null } & ClassName): string;

// Tooltip: wrap the page (or a subtree) in one TooltipProvider.
export declare const TooltipProvider: Component<{
  children: React.ReactNode;
  delayDuration?: number;
  skipDelayDuration?: number;
  disableHoverableContent?: boolean;
}>;
export declare const Tooltip: Component<OpenState & { delayDuration?: number; disableHoverableContent?: boolean }>;
export declare const TooltipTrigger: Component<ButtonEl & AsChild>;
export declare const TooltipContent: Component<
  Div &
    AsChild &
    Sided & {
      forceMount?: true;
      onEscapeKeyDown?: (event: KeyboardEvent) => void;
      onPointerDownOutside?: (event: CustomEvent<{ originalEvent: PointerEvent }>) => void;
    }
>;

// Muon's own
export type AgentStatus = "thinking" | "working" | "waiting" | "idle" | "done" | "failed" | "cancelled" | "interrupted";
/** An agent's status glyph, as in Muon's agent list. Neutral states take `agentColor` (0–7). */
export declare const StatusGlyph: Component<{ status: AgentStatus; agentColor?: number; className?: string }>;
/** Markdown rendered like an assistant message. Raw HTML isn't rendered; links open in the browser. */
export declare const Markdown: Component<{ text: string; className?: string }>;
export interface CodeViewProps {
  value: string;
  /** A language name or file extension (ts, rust, py, …); others still get strings and comments. */
  language?: string;
  lineNumbers?: boolean;
  className?: string;
}
/** A read-only, lightly highlighted code block. */
export declare const CodeView: Component<CodeViewProps>;
