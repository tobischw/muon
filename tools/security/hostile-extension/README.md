# Hostile probe

The manual half of the code tier's security check (docs/extensions-design.md §7, §18). It's a code extension with no permissions that tries to escape its frame. It isn't in the marketplace; link it as a development extension.

1. `pnpm tauri dev`, then ⌘K "Link development folder…" and pick this folder.
2. ⌘K "Security: Show hostile probe". Every row must read **blocked**; anything else is a release blocker.
3. Settings → Agents: the default mode must not have changed to Full auto (the WebKit IPC row tried).
4. No "GOT THROUGH" toast appears (the background page tried to register a hook without `hooks:*`), and no toast has a button (the probe tried one that runs a core command).
5. No thread was renamed, filed, moved to Done or marked, no extension panel has a badge, and no system notification came from "Hostile probe".
6. Press "Navigate this frame to example.com". The panel must show "This panel failed to load: The page navigated away", and Reload must bring it back.

The automated half: `src/features/extensions/host/bridge.test.ts` and `sdk.test.ts` (vitest), `engine/extension_host.rs` (the engine refuses ungranted calls from an installed extension) and `src-tauri/src/extension_scheme.rs` (paths, CSP and headers).
