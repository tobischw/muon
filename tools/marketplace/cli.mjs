#!/usr/bin/env node
// The local marketplace's command line (README.md has the details).
//
//   node tools/marketplace/cli.mjs serve [--port 7338] [--host 127.0.0.1] [--data <dir>] [--rate-limit <per minute>] [--rating-limit <per minute>] [--quiet]
//   node tools/marketplace/cli.mjs publish <folder | file.tgz> [--url <base>] [--data <dir>]
//   node tools/marketplace/cli.mjs publish --skills <folder of skills> --id <publisher.name> [--version] [--name] [--description] [--publisher]
//   node tools/marketplace/cli.mjs unpublish <id>@<version> [--reason <text>] [--undo] [--url <base>] [--data <dir>]
//   node tools/marketplace/cli.mjs list [--data <dir>]
//   node tools/marketplace/cli.mjs seed [--url <base>] [--data <dir>]

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { parseArgs } from "node:util";

import { packExtension, packSkills } from "../mock-marketplace/pack.mjs";
import { DEFAULT_URL, publishArchive, setYanked } from "./lib/client.mjs";
import { seedMarketplace } from "./lib/seed.mjs";
import { dataDirFrom, readRecords } from "./lib/store.mjs";
import { clientToken } from "./lib/token.mjs";
import { DEFAULT_HOST, DEFAULT_PORT, DEFAULT_RATE_LIMIT, DEFAULT_RATING_LIMIT, startMarketplace } from "./server.mjs";

const USAGE = `usage: node tools/marketplace/cli.mjs <command>

  serve [--port ${DEFAULT_PORT}] [--host ${DEFAULT_HOST}] [--data <dir>] [--rate-limit <per minute, 0 = off>]
        [--rating-limit <ratings per minute, 0 = off>] [--quiet]
  publish <folder | file.tgz> [--url <base>] [--data <dir>]
  publish --skills <folder of skills> --id <publisher.name> [--version <semver>] [--name <display name>]
          [--description <text>] [--publisher <name>] [--url <base>] [--data <dir>]
  unpublish <id>@<version> [--reason <text>] [--undo] [--url <base>] [--data <dir>]
  list [--data <dir>]
  seed [--url <base>] [--data <dir>]

--data defaults to $MUON_MARKETPLACE_DATA, then ~/.muon-marketplace. --url defaults to ${DEFAULT_URL}.`;

const OPTIONS = {
  data: { type: "string" },
  url: { type: "string", default: DEFAULT_URL },
  port: { type: "string", default: String(DEFAULT_PORT) },
  host: { type: "string", default: DEFAULT_HOST },
  "rate-limit": { type: "string", default: String(DEFAULT_RATE_LIMIT) },
  "rating-limit": { type: "string", default: String(DEFAULT_RATING_LIMIT) },
  quiet: { type: "boolean", default: false },
  reason: { type: "string" },
  undo: { type: "boolean", default: false },
  skills: { type: "boolean", default: false },
  id: { type: "string" },
  version: { type: "string" },
  name: { type: "string" },
  description: { type: "string" },
  publisher: { type: "string" },
  help: { type: "boolean", short: "h", default: false },
};

const COMMANDS = { serve, publish, unpublish, list, seed };

async function serve({ values }) {
  const dataDir = dataDirFrom(values.data);
  let marketplace;
  try {
    marketplace = await startMarketplace({
      dataDir,
      port: wholeNumber(values.port, "--port"),
      host: values.host,
      rateLimit: wholeNumber(values["rate-limit"], "--rate-limit"),
      ratingLimit: wholeNumber(values["rating-limit"], "--rating-limit"),
      log: values.quiet ? () => {} : (line) => console.log(line),
    });
  } catch (error) {
    if (error.code === "EADDRINUSE") throw new Error(`Port ${values.port} is in use. Is the marketplace already running?`);
    throw error;
  }
  const { token } = marketplace;
  console.log(`Muon marketplace: ${marketplace.url}`);
  console.log(`data: ${dataDir}`);
  if (token.created) console.log(`publisher token, shown this once (saved in ${token.path}):\n  ${token.token}`);
  else console.log(`publisher token: ${token.path}`);
  const stop = async () => {
    await marketplace.close();
    process.exit(0);
  };
  process.once("SIGINT", stop);
  process.once("SIGTERM", stop);
}

/** With --skills, a folder of skills becomes a skill pack first (its manifest and README are written). */
function packageFor(target, values) {
  if (values.skills) {
    const { id, version, name, description, publisher } = values;
    return packSkills(resolve(target), { id, version, name, description, publisher }).archive;
  }
  return target.endsWith(".tgz") ? readFileSync(target) : packExtension(resolve(target)).archive;
}

async function publish({ values, positionals: [target] }) {
  if (!target) throw usageError(values.skills ? "publish --skills needs a folder of skills" : "publish needs an extension folder or a .tgz");
  const token = clientToken(dataDirFrom(values.data));
  const archive = packageFor(target, values);
  const entry = await publishArchive(values.url, token, archive);
  console.log(`published ${entry.version} (${entry.size} bytes, sha256 ${entry.sha256})`);
  console.log(`  ${values.url.replace(/\/+$/, "")}/${entry.download}`);
}

async function unpublish({ values, positionals: [target] }) {
  const at = target?.lastIndexOf("@") ?? -1;
  if (at <= 0) throw usageError("unpublish needs <id>@<version>, e.g. muon-samples.paper-theme@1.1.0");
  const [id, version] = [target.slice(0, at), target.slice(at + 1)];
  const token = clientToken(dataDirFrom(values.data));
  await setYanked(values.url, token, id, version, !values.undo, values.reason);
  console.log(values.undo ? `${id} ${version} is listed again` : `yanked ${id} ${version}: no new installs or updates, existing installs keep working`);
}

function list({ values }) {
  const dataDir = dataDirFrom(values.data);
  const records = readRecords(dataDir);
  if (records.length === 0) {
    console.log(`No extensions in ${dataDir}. Publish one, or run: node tools/marketplace/cli.mjs seed`);
    return;
  }
  for (const record of records) {
    const newest = record.versions.find((v) => !v.yanked) ?? record.versions[0];
    console.log(`${record.id}  ${newest.listing.displayName}  (${record.downloads} downloads)`);
    for (const { entry, yanked } of record.versions) {
      const note = yanked ? `  yanked ${yanked.at}${yanked.reason ? `: ${yanked.reason}` : ""}` : "";
      console.log(`  ${entry.version}  ${entry.publishedAt}  engines.muon ${entry.engines.muon}${note}`);
    }
  }
}

async function seed({ values }) {
  const token = clientToken(dataDirFrom(values.data));
  const result = await seedMarketplace({ url: values.url, token, log: (line) => console.log(line) });
  console.log(
    `seeded ${values.url}: ${result.published.length} published, ${result.existing.length} already there, ${result.skipped.length} skipped, sample ratings for ${result.rated.length}`,
  );
}

function wholeNumber(text, flag) {
  if (!/^\d+$/.test(text)) throw usageError(`${flag} must be a whole number`);
  return Number(text);
}

function usageError(message) {
  return Object.assign(new Error(`${message}\n\n${USAGE}`), { exitCode: 2 });
}

async function main() {
  const { values, positionals } = parseArgs({ allowPositionals: true, options: OPTIONS });
  const [name, ...rest] = positionals;
  if (values.help || !name) {
    console.log(USAGE);
    return;
  }
  const command = COMMANDS[name];
  if (!command) throw usageError(`Unknown command ${name}`);
  await command({ values, positionals: rest });
}

main().catch((error) => {
  console.error(error.message);
  process.exit(error.exitCode ?? 1);
});
