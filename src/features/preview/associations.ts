// Which viewer each file type opens with (`preview.associations`), remembered from the preview's
// "Open with" choice. Values are extension preview ids (`<extensionId>/<previewId>`). Pure.

/** File extension → viewer id; the engine checks the shape. */
export type Associations = Record<string, string>;

/** The file type associations are keyed by: the name's last extension, lowercased; null without one. */
export function fileType(path: string): string | null {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : null;
}

const VIEWER_MODE = "ext:";

/** The mode remembered for `path`'s type, if the file still offers it. */
export function rememberedMode(associations: Associations, path: string, modes: readonly string[]): string | null {
  const type = fileType(path);
  const viewer = type ? associations[type] : undefined;
  const mode = viewer && `${VIEWER_MODE}${viewer}`;
  return mode && modes.includes(mode) ? mode : null;
}

/**
 * The associations after the user picked `mode` for `path`: an extension viewer is remembered,
 * Preview forgets the choice, Source changes nothing. Null when nothing changes.
 */
export function withChoice(associations: Associations, path: string, mode: string): Associations | null {
  const type = fileType(path);
  if (!type || mode === "source") return null;
  if (mode.startsWith(VIEWER_MODE)) {
    const viewer = mode.slice(VIEWER_MODE.length);
    return associations[type] === viewer ? null : { ...associations, [type]: viewer };
  }
  if (!(type in associations)) return null;
  const rest = { ...associations };
  delete rest[type];
  return rest;
}
