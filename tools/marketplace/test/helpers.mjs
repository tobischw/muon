// Shared by the marketplace tests: servers on temp data dirs and port 0,
// seeded with the mock's sample extensions and sample ratings, and small
// fixture packages.

import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { packExtension } from "../../mock-marketplace/pack.mjs";
import { seedMarketplace, SAMPLE_EXTENSIONS } from "../lib/seed.mjs";
import { startMarketplace } from "../server.mjs";

const PAPER_THEME = join(SAMPLE_EXTENSIONS, "muon-samples.paper-theme@1.1.0");

/** A fresh temp data dir; `remove` deletes it. */
export function tempDataDir() {
  const dataDir = mkdtempSync(join(tmpdir(), "muon-marketplace-test-"));
  return { dataDir, remove: () => rmSync(dataDir, { recursive: true, force: true }) };
}

/** A server on `dataDir` and a free port, without rate limits unless asked. */
export function startTestServer({ dataDir, rateLimit = 0, ratingLimit = 0, flushDelayMs } = {}) {
  return startMarketplace({ dataDir, port: 0, rateLimit, ratingLimit, flushDelayMs });
}

/** A server on a new temp data dir with every sample extension published. `stop` also deletes the dir. */
export async function startSeededServer(options = {}) {
  const temp = tempDataDir();
  const marketplace = await startTestServer({ dataDir: temp.dataDir, ...options });
  await seedMarketplace({ url: marketplace.url, token: marketplace.token.token });
  return {
    ...marketplace,
    async stop() {
      await marketplace.close();
      temp.remove();
    },
  };
}

export async function getJson(url, init) {
  const response = await fetch(url, init);
  return { status: response.status, headers: response.headers, body: await response.json() };
}

export function post(marketplace, path, body, { token = marketplace.token.token, query = "" } = {}) {
  return fetch(`${marketplace.url}/${path}${query}`, {
    method: "POST",
    body,
    headers: token ? { Authorization: `Bearer ${token}` } : {},
  });
}

/** A copy of the paper theme with its manifest changed by `edit`, packed. */
export function paperThemePackage(edit) {
  const folder = mkdtempSync(join(tmpdir(), "muon-marketplace-paper-"));
  try {
    cpSync(PAPER_THEME, folder, { recursive: true });
    const path = join(folder, "muon-extension.json");
    const manifest = JSON.parse(readFileSync(path, "utf8"));
    writeFileSync(path, JSON.stringify(edit(manifest), null, 2));
    return packExtension(folder).archive;
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}
