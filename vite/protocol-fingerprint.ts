// The protocol fingerprint, computed exactly as crates/muon-protocol/build/protocol_fingerprint.rs does,
// and served to the UI as `virtual:muon-protocol`. The UI compares it with the running engine's
// (`api.engineInfo`) to notice an engine older than itself, as under `pnpm dev:steady`.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import type { Plugin } from "vite";

/** A source file: its path relative to `crates/muon-protocol/src` (with `/`) and its contents. */
export interface SourceFile {
  path: string;
  contents: Uint8Array;
}

/**
 * The first 12 hex characters of a SHA-256 over every file, sorted by path, each framed as
 * `<path>\n<byte length>\n<contents>`.
 */
export function fingerprint(files: SourceFile[]): string {
  const hash = createHash("sha256");
  for (const file of [...files].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0))) {
    hash.update(`${file.path}\n${file.contents.byteLength}\n`);
    hash.update(file.contents);
  }
  return hash.digest("hex").slice(0, 12);
}

/** `protocol.rs`, plus every `.rs` file under `protocol/` if the module has been split. */
export function protocolFiles(src: string): SourceFile[] {
  const files = [{ path: "protocol.rs", contents: readFileSync(join(src, "protocol.rs")) }];
  const dir = join(src, "protocol");
  if (isDir(dir)) collectRs(dir, "protocol", files);
  return files;
}

function collectRs(dir: string, relative: string, files: SourceFile[]) {
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    const path = `${relative}/${name}`;
    if (isDir(full)) collectRs(full, path, files);
    else if (name.endsWith(".rs")) files.push({ path, contents: readFileSync(full) });
  }
}

function isDir(path: string): boolean {
  try {
    return statSync(path).isDirectory();
  } catch {
    return false;
  }
}

const MODULE_ID = "virtual:muon-protocol";
const RESOLVED_ID = `\0${MODULE_ID}`;

/** Serves `export const PROTOCOL` from `virtual:muon-protocol`, hashing `src` (the engine's) when loaded. */
export function protocolFingerprintPlugin(src: string): Plugin {
  return {
    name: "muon-protocol-fingerprint",
    resolveId: (id) => (id === MODULE_ID ? RESOLVED_ID : undefined),
    load: (id) => (id === RESOLVED_ID ? `export const PROTOCOL = ${JSON.stringify(fingerprint(protocolFiles(src)))};` : undefined),
    configureServer(server) {
      // The dev server caches a loaded module until it's invalidated, and it doesn't watch crates/.
      // Dropping the cached copy on each request makes ⌘R after a protocol edit hash it again.
      server.middlewares.use((req, _res, next) => {
        if (req.url?.includes(MODULE_ID)) {
          const graph = server.environments.client.moduleGraph;
          const module = graph.getModuleById(RESOLVED_ID);
          if (module) graph.invalidateModule(module);
        }
        next();
      });
    },
  };
}
