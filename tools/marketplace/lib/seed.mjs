// Seeding: publish the mock marketplace's sample extensions to a running
// server, so a fresh local marketplace has something in it.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { isClaudeCodePlugin } from "../../mock-marketplace/lib/manifest.mjs";
import { packExtension } from "../../mock-marketplace/pack.mjs";
import { publishArchive, updateSettings } from "./client.mjs";

const MOCK_DIR = fileURLToPath(new URL("../../mock-marketplace/", import.meta.url));
export const SAMPLE_EXTENSIONS = join(MOCK_DIR, "extensions");
const SAMPLE_CATALOG = join(MOCK_DIR, "catalog.json");

/**
 * Publish every Muon extension folder in `extensionsDir`. Versions already
 * published are skipped, so seeding twice changes nothing.
 *
 * From the mock's catalog.json it carries over each version's publish date
 * and each extension's download count (as the starting count of a new
 * extension), and sets `featured` and `verifiedPublishers` to the catalog's.
 * Its name, display name and categories stay the local marketplace's own.
 * @returns {Promise<{published: string[], existing: string[], skipped: string[]}>}
 */
export async function seedMarketplace({ url, token, extensionsDir = SAMPLE_EXTENSIONS, catalog = readCatalog(), log = () => {} }) {
  const result = { published: [], existing: [], skipped: [] };
  const folders = readdirSync(extensionsDir, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .sort();
  for (const folder of folders) {
    const path = join(extensionsDir, folder);
    if (isClaudeCodePlugin(path)) {
      result.skipped.push(folder);
      log(`skipped ${folder} (a Claude Code plugin: install it from its folder)`);
      continue;
    }
    const packed = packExtension(path);
    const { id, version } = packed.manifest;
    const history = catalog.extensions?.[id] ?? {};
    const query = new URLSearchParams();
    if (history.published?.[version]) query.set("publishedAt", history.published[version]);
    if (history.downloads) query.set("downloads", String(history.downloads));
    try {
      await publishArchive(url, token, packed.archive, query);
      result.published.push(`${id}@${version}`);
      log(`published ${id} ${version}`);
    } catch (error) {
      if (error.status === undefined) throw error; // The server isn't reachable: nothing about this extension.
      if (error.status !== 409) throw new Error(`${id} ${version}: ${error.message}`);
      result.existing.push(`${id}@${version}`);
      log(`already published: ${id} ${version}`);
    }
  }
  await updateSettings(url, token, { featured: catalog.featured ?? [], verifiedPublishers: catalog.verifiedPublishers ?? [] });
  return result;
}

function readCatalog() {
  return JSON.parse(readFileSync(SAMPLE_CATALOG, "utf8"));
}
