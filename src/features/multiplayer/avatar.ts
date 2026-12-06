// People's pictures (docs/multiplayer/ux.md §6): where a picture is served, and what an avatar
// shows while it loads. A member carries only their picture's hash; the `muon-avatar` scheme
// (src-tauri/src/avatar_scheme.rs) serves it, from this Mac or fetched once from the host. Pure.
import type { RunnerId } from "@/lib/protocol";

const HASH = /^[0-9a-f]{64}$/;
const RUNNER = /^[A-Za-z0-9_]{1,64}$/;

/**
 * The address of the picture named `hash` on `runner`, the host whose members carry it ("local"
 * for this Mac's own, and for your own picture). It's named by its content, so it doubles as the
 * cache key: the same picture loads once. Null without a picture or a runner, or for a hash that
 * isn't one.
 */
export function pictureUrl(runner: RunnerId | null | undefined, hash: string | null | undefined, windows = isWindows()): string | null {
  if (!runner || !hash || !RUNNER.test(runner) || !HASH.test(hash)) return null;
  // WebView2 only routes custom schemes through `http://<scheme>.localhost`.
  const origin = windows ? "http://muon-avatar.localhost" : "muon-avatar://localhost";
  return `${origin}/${runner}/${hash}`;
}

/** How far one picture got: an avatar shows it only once it has loaded. */
export interface PictureLoad {
  src: string | null;
  loaded: boolean;
}

export const NOT_LOADED: PictureLoad = { src: null, loaded: false };

/** The picture at `src` loaded; another picture since starts over. */
export function pictureLoaded(src: string): PictureLoad {
  return { src, loaded: true };
}

/** The face an avatar shows: the picture once it has loaded, the initials before, without one, and when it fails. */
export function avatarFace(picture: string | null | undefined, load: PictureLoad): "picture" | "initials" {
  return picture && load.src === picture && load.loaded ? "picture" : "initials";
}

function isWindows(): boolean {
  return typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
}
