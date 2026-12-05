// The publisher token: one secret per data dir that authorizes publishing,
// yanking and settings changes. It lives in <data>/publisher-token, mode 0600.

import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { writeFileAtomic } from "./files.mjs";

const TOKEN_FILE = "publisher-token";
const TOKEN_ENV = "MUON_MARKETPLACE_TOKEN";

/** The data dir's token, created on first use. `created` says whether it was just made. */
export function ensureToken(dataDir) {
  const path = join(dataDir, TOKEN_FILE);
  if (existsSync(path)) return { path, token: readFileSync(path, "utf8").trim(), created: false };
  const token = `mpt_${randomBytes(32).toString("base64url")}`;
  writeFileAtomic(path, `${token}\n`, { mode: 0o600 });
  return { path, token, created: true };
}

/** The token a client sends: $MUON_MARKETPLACE_TOKEN, else the data dir's file. */
export function clientToken(dataDir) {
  if (process.env[TOKEN_ENV]) return process.env[TOKEN_ENV];
  const path = join(dataDir, TOKEN_FILE);
  if (!existsSync(path)) {
    throw new Error(`No publisher token in ${path}. Start the server once (pnpm marketplace) to create it, or set ${TOKEN_ENV}.`);
  }
  return readFileSync(path, "utf8").trim();
}

/** Whether an Authorization header carries `token`, compared in constant time. */
export function isAuthorized(header, token) {
  const match = /^Bearer\s+(\S+)$/i.exec(header ?? "");
  if (!match) return false;
  // Hashing first gives equal lengths, which timingSafeEqual needs, without leaking the token's length.
  const digest = (text) => createHash("sha256").update(text).digest();
  return timingSafeEqual(digest(match[1]), digest(token));
}
