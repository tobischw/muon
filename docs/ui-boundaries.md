# UI feature boundaries

Plan for the deferred refactor in the "React UI" section of `audit-2026-12-05.md`. Nothing here is done yet except where marked. Numbers were measured on 2026-12-05 while other agents were editing, so expect small drift.

## 1. Problem

Measured over the 525 `.ts`/`.tsx` files in `src/features/**`, resolving `@/features/<x>/...` and relative imports to a feature folder:

- 396 import statements cross a feature boundary: 376 deep (`@/features/chat/items/Markdown`), 20 through a feature root. All of them use the `@/features/` alias; no relative path climbs into another feature.
- 121 directed feature-to-feature edges. **36 feature pairs import each other** (the audit said 38; the two-pair difference is drift or counting, the order of size is right).
- Every feature except `brand`, `onboarding` and `palette` is in one import cycle: 19 features form a single strongly connected component. There is no layering today.
- `workspace` is the hub: 60 imports in from 14 features, 54 out to 11. `workspace/open.ts` has 26 importing files in 12 features (`openAgent` 16, `openPanel` 11). `workspace/tabs-store` and `preferences/store` have 16 importers each.
- Only 5 features have an `index.ts`: `artifacts`, `brand`, `extensions`, `preferences`, `providers`.
- 24 `.tsx` files (31 calls) call `api.*` from `@/lib/api` directly. The audit's 38 also counted the dockview `api` prop in `PanelTab.tsx`, `NewThreadPanel.tsx` and `Workspace.tsx`, which is not the engine API.
- Components write store state directly: `useExtensionsView.setState` (`ExtensionSidebar.tsx` x4, `ManageSourcesDialog.tsx`), `useSettingsSection.setState` (`PreferencesPage.tsx:153`), `useCommandDialogs.setState` (`CommandDialogs.tsx:36`). Calls to named actions through `getState()` (`useTidy.getState().setOpen`, `usePreferences.getState().set`) are fine and stay.

## 2. Target shape

- Each feature has an `index.ts` that is its public API. Other features, `src/app` and `src/sdk` import only `@/features/<x>`. Inside a feature, files keep relative imports.
- Dependencies point one way. Layers, bottom to top:
  1. `src/lib`, `src/store`, `src/hooks`, `src/components` (no feature imports).
  2. Domain features: `workspace` (shell only, see step 3), `agents`, `artifacts`, `preview`, `mermaid`, `diffs`, `editor` (new, from `inspector/monaco`), `tasks`, `processes`, `providers`, `themes`.
  3. `content` (new: Markdown and media), then `chat`, `external`, `extensions`, `file-chat`, `widgets`, `project`, `projects`, `inspector`.
  4. Composition in `src/app`: dock panels, the preferences page, `palette`, `onboarding`.
- Shared leaf components live in `src/components`:
  - Done: `Segmented` (from `preview`, 4 features), `RelativeTime` (from `artifacts`, 3; its `formatRelative` moved to `src/lib/format.ts`), `CopyButton` (from `preferences`, 3).
  - Next: `inspector/PanelMessage` (4 features, no feature imports), `artifacts/Loaded` and `artifacts/ArtifactBadge` (2 each, no feature imports), `preferences/controls/BooleanControl` (2).
  - Not leaves, so they move to the `content` feature instead: `chat/items/Markdown` (6 features), `chat/items/media/ImageLightbox`, `FileLink` (3 each), `LazyImage` (2).
  - `agents/StatusGlyph` (4 features and the SDK) stays in `agents` and is exported from its index.

The repo has **no ESLint** (no dependency, no config; only `tsc` and vitest). Two ways to enforce the rule:

```js
// eslint.config.js: needs eslint + typescript-eslint as new dev dependencies
import tseslint from "typescript-eslint";
export default tseslint.config({
  files: ["src/**/*.{ts,tsx}"],
  languageOptions: { parser: tseslint.parser },
  rules: {
    "no-restricted-imports": ["error", {
      patterns: [{
        regex: "^@/features/[^/]+/.+",
        message: "Import the feature's index (@/features/<name>), not its files.",
      }],
    }],
  },
});
```

Because intra-feature imports are all relative today, this one pattern needs no per-feature overrides. Without adding ESLint, a vitest test (`src/features/boundaries.test.ts`) can do the same check with the script used for these numbers: fail on any `@/features/<x>/<path>` import, and on any import that points up a layer. Prefer the test: it needs no new dependency and can also check layer direction. Either way, start with an allowlist of sealed features and grow it.

## 3. Mutual pairs

Counts are import statements each way. The "smaller side" column names what has to move.

| A | B | A→B | B→A | Smaller side |
|---|---|---|---|---|
| agents | chat | 4 | 19 | `chat/actions` (archive, fork, pin, stop), `chat/items/questions` |
| agents | workspace | 11 | 9 | `ThreadsPanel`, `PanelTab` use agent components |
| artifacts | chat | 4 | 15 | Markdown, ImageLightbox, LazyImage, file-refs |
| chat | external | 15 | 4 | Markdown, FileLink, `attachments/rules` |
| inspector | workspace | 7 | 12 | `open`, `drag`, `tabs-store` |
| chat | widgets | 4 | 9 | `Transcript` renders `WidgetView` |
| diffs | workspace | 2 | 11 | `workspace/open` |
| extensions | workspace | 8 | 5 | `ExtensionPanel`, `panel-entries` |
| chat | workspace | 7 | 3 | `AgentPanel`, `NewThreadPanel`, `GroupPanelsMenu` |
| extensions | external | 4 | 6 | `ContributionsList` shows external agents |
| extensions | preferences | 7 | 3 | `PreferencesPage`, `SettingControl` |
| project | workspace | 7 | 3 | `ProjectPanel`, `TopTabs` |
| artifacts | preview | 6 | 3 | `FilePreview` uses badge, kind, Loaded |
| chat | project | 3 | 6 | `project/actions`, `default-model` |
| diffs | inspector | 4 | 5 | `inspector/monaco`, `PanelMessage` |
| agents | project | 4 | 3 | `project/build` uses agents format, activity, Elapsed |
| artifacts | workspace | 3 | 4 | `artifacts/open`, `delete` use dock |
| inspector | preferences | 2 | 5 | monaco options read `preferences/store` |
| chat | file-chat | 4 | 2 | FileLink, `attachments/store` |
| extensions | themes | 2 | 4 | `color-theme` uses `themes/preview` |
| chat | tasks | 4 | 1 | `chat/drafts-store` |
| chat | extensions | 3 | 2 | Markdown, `chat/drafts-store` |
| extensions | preview | 1 | 4 | `preview/kind` (type only) |
| external | preferences | 3 | 2 | `PreferencesPage` composes external sections |
| file-chat | workspace | 3 | 2 | `FilePanel`, `panel-tab-menu` |
| preferences | providers | 2 | 3 | `PreferencesPage`, `ModelControl` |
| chat | diffs | 3 | 1 | `chat/transcript-agent` |
| extensions | project | 2 | 2 | `ContributionsList` shows MCP rows |
| extensions | inspector | 3 | 1 | monaco `setup` reads editor themes |
| processes | workspace | 1 | 3 | `workspace/open` |
| chat | projects | 1 | 2 | `NewThreadView` composes `NewProjectComposer` |
| preferences | project | 2 | 1 | `CopyButton` (moved, pair ended) |
| preferences | themes | 2 | 1 | `themes/preview` reads `preferences/store` |
| projects | workspace | 2 | 1 | `TopTabs` uses `open-folder` |
| agents | providers | 1 | 1 | `providers/limits` uses `agents/format` |
| mermaid | preview | 1 | 1 | `Segmented` (moved, pair ended) |

## 4. Order

Each step is a set of moves with no behaviour change, followed by `tsc`, tests, and a rerun of the script.

0. **Done.** `Segmented`, `RelativeTime`, `CopyButton` to `src/components`. Ends `mermaid`↔`preview` and `preferences`↔`project` (34 pairs left).
1. **Move pure modules down.** `chat/drafts-store` and `preferences/store` + `preferences/model` to `src/store`; `chat/items/questions`, `chat/attachments/rules`, `artifacts/kind`, the `preview/kind` types and `agents/format` (merged with `providers/model` `formatTokens`, see audit) to `src/lib`; `PanelMessage`, `Loaded`, `ArtifactBadge` to `src/components`. Ends `chat`↔`tasks`, `extensions`↔`preview`, `agents`↔`providers`, `inspector`↔`preferences`, `preferences`↔`themes`, and the store half of every `preferences` pair.
2. **Seal the leaves.** Add `index.ts` and switch importers for `brand`, `mermaid`, `tasks`, `processes`, `themes`, `diffs`, `providers`, `artifacts`, then `agents`. Turn on the check for each sealed feature.
3. **Split `workspace`.** Keep the shell in `workspace` (`open.ts`, `tabs-store`, `drag`, `placement`, `dock-registry`, panel param types). Move the panel components (`workspace/panels/*.tsx`), the panel registry and `panel-icons.ts` to `src/app/dock/`; each registration supplies its title, icon and tab glyph, so `panels.ts` stops importing `artifacts` and `diffs`. Ends all 10 `workspace` pairs. Update the "Dock panels" line in `CLAUDE.md`.
4. **New `content` feature.** Move `chat/items/Markdown`, `chat/items/media/*`, `chat/transcript-agent` and `QuestionForm` out of `chat`. It sits above `diffs` and `mermaid` and below everything that renders text. Ends `artifacts`↔`chat`, `external`↔`chat`, `file-chat`↔`chat` (with `attachments/store` to `src/store`), `widgets`↔`chat`, `chat`↔`diffs`, `chat`↔`extensions`.
5. **Thread commands to `agents`.** `archiveThread`, `forkAt`, `pinThread`, `stopAgent` move from `chat/actions` to `agents/actions.ts`; `project/context-progress`, `chat/context-meter` and `chat/tool-icons` move to `agents`; `openProjectOverview` becomes a `workspace/open.ts` helper. Ends `agents`↔`chat`, `agents`↔`project`, `chat`↔`project`.
6. **Composition up.** `PreferencesPage`, `extensions/ContributionsList` and `chat/NewThreadView` each assemble parts of several features. Move them to `src/app`, or have features register sections into them. Ends the remaining `preferences` pairs, `extensions`↔`external`, `extensions`↔`project`, `chat`↔`projects`.
7. **The rest.** `inspector/monaco` becomes the `editor` feature; `extensions` registers editor themes into it (ends `diffs`↔`inspector`, `extensions`↔`inspector`). `FilePreview` takes the artifact badge as a prop (ends `artifacts`↔`preview`). Theme application moves from `extensions/contributions/color-theme` into `themes` (ends `extensions`↔`themes`).

## 5. `api.*` out of components

Components that call `api.*` directly (calls in brackets):

- chat: `PermissionCard` (`resolvePermission`, `configureAgent`), `SubagentComposer` (`sendMessage`, `configureAgent`), `ThreadComposer` (`configureAgent`), `NewThreadView` (`createThread`), `QuestionForm` (`answerQuestion`)
- inspector: `ChangesPanel` (`listChanges`, `turnChanges`, `mergeThread`), `FileTree` (`listChanges`), `CommitPopover` (`commitThread`), `CodeSearch` (`searchCode`)
- extensions: `ExtensionPreview` (`readAsset`, `readFile`), `ManageSourcesDialog` (`addMarketplace`), `ExtensionSettingsSummary` (`extensionDetail`), `ExtensionDetail` (`setupRuntime`)
- external: `SharedWith` (`removeParticipant`), `FileRequestCard` (`resolveExternalFiles`), `ExternalAgentsSection` (`setExternalAgentToken`)
- widgets: `WidgetButton` (`runWidgetCommand`, `sendMessage`), `WidgetView` (`submitWidget`)
- agents: `DeleteThreadDialog` (`deleteThread`), `CleanupBanner` (`listChanges`)
- providers: `ProvidersSection` (`providersDir`), `AddProviderDialog` (`providerTemplate`)
- project: `ProjectScreenshots` (`listArtifacts`); preview: `FilePreview` (`readFile`)

Target: commands (writes) go through a named function in the feature's `actions.ts` (7 features have one; add it to `inspector`, `external`, `agents`, `providers`), which also owns error toasts and store updates. Reads that feed a view go through a hook (`use-changes.ts`, `use-file.ts` already exists in `preview`). Direct `setState` calls become named actions on the store (`setQuery`, `setFilter`, `closeSources`, `showSection`, `clearOutput`). Once done, a check like the one above can forbid `@/lib/api` in `.tsx` files.

`chat/Transcript.tsx` (416 lines, 8 components and hooks plus 5 helpers, imports from 5 other features) should be split while doing step 4: `Item` (the per-item switch, ~120 lines) into `TranscriptItem.tsx`, `AnswerFrame` and `AssistantText` into their own files, and the pure helpers (`groupKeys`, `firstLine`, `isShown`, `lengthOf`) plus `useArrivals` and `useScrollToFocusedItem` into `.ts` modules with tests.
