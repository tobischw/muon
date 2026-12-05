// The frame host for code extensions (docs/extensions-design.md §7, §8): sandboxed iframes for
// panels, previews and background pages, and the bridge that checks their calls.
export { ExtensionHost } from "./ExtensionHost";
export { ExtensionFrame } from "./ExtensionFrame";
export { StatusItems } from "./StatusItems";
export { openExtensionPanel } from "./open-panel";
export { runCodeCommand, runRuntimeCommand } from "./frames";
export { useExtensionHost, visibleRuntimeCommands, type RegisteredCommand } from "./store";
