// Constants of the muon-marketplace/1 protocol (docs/marketplace-protocol.md).

export const PROTOCOL = "muon-marketplace/1";
export const SCHEMA_VERSION = 1;

export const LIMITS = {
  indexBytes: 8 * 1024 * 1024,
  archiveBytes: 20 * 1024 * 1024,
  maxUnpackedBytes: 100 * 1024 * 1024,
  maxEntries: 5000,
  iconBytes: 256 * 1024,
  /** External agents' icons, which Muon embeds as data: URLs. */
  agentIconBytes: 64 * 1024,
  instructionBytes: 8 * 1024,
};

/** Where a version's files live, relative to the source URL. */
export function versionDir(id, version) {
  return `extensions/${id}/${version}`;
}

export function archiveName(id, version) {
  return `${id}-${version}.tgz`;
}
