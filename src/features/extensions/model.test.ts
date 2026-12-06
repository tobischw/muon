import { describe, expect, it } from "vitest";
import type { Capability, ExtensionSummary, MarketplaceEntry, MarketplaceSourceSummary } from "@/lib/protocol";
import {
  capabilityHeadline,
  capabilityMark,
  devConsentKey,
  devLinksAwaitingConsent,
  extensionState,
  filterInstalled,
  groupCapabilities,
  installLabel,
  marketplaceSections,
  needsConsent,
  otherInstallableVersions,
  riskSummary,
  sourceLabel,
  sourceUrlProblem,
  trustNotice,
  updateChanges,
  versionNote,
  withUpdates,
} from "./model";

const cap = (id: string, group: Capability["group"], text = id): Capability => ({ id, group, text, detail: null });

const CAPABILITIES = [
  cap("theme", "low"),
  cap("network:https://api.acme.dev", "data"),
  cap("hooks:PreToolUse", "agents"),
  cap("shell:hooks.PreToolUse", "code"),
  cap("mcp:fetch", "code"),
];

function summary(overrides: Partial<ExtensionSummary> = {}): ExtensionSummary {
  return {
    id: "acme.kit",
    version: "1.0.0",
    displayName: "Kit",
    description: "Does things",
    icon: null,
    categories: ["tools"],
    source: { kind: "marketplace", sourceId: "muon", url: "https://m.dev", sha256: "x" },
    status: "active",
    enabledGlobally: true,
    projectOverride: null,
    problems: [],
    runtimeProblems: [],
    update: null,
    reloadedAt: null,
    pendingPermissions: [],
    byOrganization: false,
    contributes: [],
    guardOff: null,
    ...overrides,
  };
}

describe("devLinksAwaitingConsent", () => {
  it("asks about a dev folder's unapproved capabilities once per set", () => {
    const dev = summary({ id: "acme.dev", source: { kind: "dev", path: "/src/dev" }, pendingPermissions: ["shell"] });
    const approved = summary({ id: "acme.ok", source: { kind: "dev", path: "/src/ok" } });
    const installed = summary({ pendingPermissions: ["shell"] });
    expect(devLinksAwaitingConsent([dev, approved, installed], new Set()).map((e) => e.id)).toEqual(["acme.dev"]);
    const asked = new Set([devConsentKey(dev)]);
    expect(devLinksAwaitingConsent([dev], asked)).toEqual([]);
    const more = { ...dev, pendingPermissions: ["shell", "mcp:fetch"] };
    expect(devLinksAwaitingConsent([more], asked).map((e) => e.id)).toEqual(["acme.dev"]);
  });
});

describe("groupCapabilities", () => {
  it("groups by risk, highest first, leaving out empty groups", () => {
    const sections = groupCapabilities(CAPABILITIES);
    expect(sections.map((s) => s.group)).toEqual(["agents", "code", "data", "low"]);
    expect(sections[0].title).toBe("Can change what agents do");
    expect(sections[1].items.map((i) => i.capability.id)).toEqual(["shell:hooks.PreToolUse", "mcp:fetch"]);
  });

  it("marks an update's new capabilities and lists them first in their group", () => {
    const sections = groupCapabilities(CAPABILITIES, ["mcp:fetch"]);
    const code = sections.find((s) => s.group === "code")!;
    expect(code.items.map((i) => [i.capability.id, i.isNew])).toEqual([
      ["mcp:fetch", true],
      ["shell:hooks.PreToolUse", false],
    ]);
    expect(sections.flatMap((s) => s.items).filter((i) => i.isNew)).toHaveLength(1);
  });

  it("matches an index's ids without detail hashes", () => {
    const hashed = [cap("mcp:fetch#1a2b3c4d5e6f", "code"), cap("theme", "low")];
    const items = groupCapabilities(hashed, ["mcp:fetch"]).flatMap((s) => s.items);
    expect(items.map((i) => [i.capability.id, i.isNew])).toEqual([
      ["mcp:fetch#1a2b3c4d5e6f", true],
      ["theme", false],
    ]);
  });
});

describe("update diff", () => {
  it("says what an update adds and changes", () => {
    const changed = CAPABILITIES.map((c) => (c.id === "mcp:fetch" ? { ...c, previousDetail: "uvx old-fetch" } : c));
    expect(updateChanges(changed, ["mcp:fetch", "theme"])).toBe("1 new capability and 1 changed capability");
    expect(updateChanges(CAPABILITIES, ["mcp:fetch", "theme"])).toBe("2 new capabilities");
    expect(updateChanges(CAPABILITIES, [])).toBeNull();
  });

  it("labels changed capabilities apart from new ones", () => {
    const fetch = CAPABILITIES.find((c) => c.id === "mcp:fetch")!;
    expect(capabilityMark({ capability: fetch, isNew: false })).toBeNull();
    expect(capabilityMark({ capability: fetch, isNew: true })).toBe("New");
    expect(capabilityMark({ capability: { ...fetch, previousDetail: "uvx old" }, isNew: true })).toBe("Changed");
  });

  it("asks for fresh installs and for updates that add capabilities only", () => {
    expect(needsConsent({ replaces: null, newPermissions: [] })).toBe(true);
    expect(needsConsent({ replaces: "1.0.0", newPermissions: [] })).toBe(false);
    expect(needsConsent({ replaces: "1.0.0", newPermissions: ["shell"] })).toBe(true);
  });
});

describe("risk wording", () => {
  it("summarizes high-risk groups in plain words", () => {
    expect(riskSummary(CAPABILITIES)).toBe("change what agents do, run code on your computer and read or send your data");
    expect(riskSummary([cap("theme", "low")])).toBeNull();
  });

  it("names the publisher in the trust notice, only when something is high risk", () => {
    expect(trustNotice([cap("shell", "code")], "Acme")).toBe("This extension can run code on your computer. Install it only if you trust Acme.");
    expect(trustNotice([cap("theme", "low")], "Acme")).toBeNull();
  });

  it("gives a one-line headline for Settings", () => {
    expect(capabilityHeadline([cap("shell", "code"), cap("agents:control", "muon")])).toBe("Can run code on your computer · Can change Muon");
    expect(capabilityHeadline([cap("theme", "low")])).toBe("Low risk");
  });
});

describe("installed list", () => {
  it("shows problems over an update over enablement", () => {
    expect(extensionState(summary())).toBe("enabled");
    expect(extensionState(summary({ projectOverride: "disabled" }))).toBe("disabled");
    expect(extensionState(summary({ update: { version: "2.0.0", newPermissions: [] } }))).toBe("update");
    expect(extensionState(summary({ problems: ["contributes.themes[0]: bad color"], update: { version: "2.0.0", newPermissions: [] } }))).toBe("problems");
  });

  it("filters by every word and category, with built-in extensions last", () => {
    const list = [
      summary({ id: "muon.themes", displayName: "Themes", source: { kind: "bundled" }, categories: ["themes"] }),
      summary({ id: "acme.paper", displayName: "Paper", description: "Warm low-glare theme", categories: ["themes"] }),
      summary({ id: "acme.guard", displayName: "Guardrails", description: "Blocks dangerous commands", categories: ["hooks"] }),
    ];
    expect(filterInstalled(list, "").map((e) => e.id)).toEqual(["acme.guard", "acme.paper", "muon.themes"]);
    expect(filterInstalled(list, "warm theme").map((e) => e.id)).toEqual(["acme.paper"]);
    expect(filterInstalled(list, "", "themes").map((e) => e.id)).toEqual(["acme.paper", "muon.themes"]);
  });

  it("filters installed extensions and updates by what they contribute", () => {
    const update = { version: "2.0.0", newPermissions: [] };
    const list = [
      summary({ id: "acme.mika", displayName: "Mika", contributes: ["externalAgents", "settings"], update }),
      summary({ id: "acme.paper", displayName: "Paper", contributes: ["themes"], update }),
      summary({ id: "acme.ink", displayName: "Ink", contributes: ["themes", "editorThemes"] }),
    ];
    expect(filterInstalled(list, "", null, "externalAgents").map((e) => e.id)).toEqual(["acme.mika"]);
    expect(filterInstalled(list, "", null, "themes").map((e) => e.id)).toEqual(["acme.ink", "acme.paper"]);
    expect(filterInstalled(list, "ink", null, "themes").map((e) => e.id)).toEqual(["acme.ink"]);
    expect(filterInstalled(list, "", null, "panels")).toEqual([]);
    expect(withUpdates(list).map((e) => e.id)).toEqual(["acme.mika", "acme.paper"]);
    expect(withUpdates(list, "themes").map((e) => e.id)).toEqual(["acme.paper"]);
  });
});

describe("marketplace", () => {
  const source = (id: string, name: string): MarketplaceSourceSummary => ({ id, name, url: `https://${id}.dev`, enabled: true, extensionCount: 1, fetchedAt: 0, error: null });
  const entry = (id: string, overrides: Partial<MarketplaceEntry> = {}): MarketplaceEntry => ({
    id,
    source: "muon",
    displayName: id,
    description: "",
    publisher: { id: "acme", displayName: "Acme", verified: false },
    categories: [],
    keywords: [],
    icon: null,
    downloads: 0,
    updatedAt: "2026-12-01T00:00:00Z",
    latest: "1.0.0",
    compatible: true,
    installed: null,
    featured: false,
    permissions: [],
    contributes: {},
    rating: null,
    ...overrides,
  });

  it("labels entries from sources other than the default", () => {
    const sources = [source("muon", "Muon"), source("acme", "Acme Market")];
    expect(sourceLabel("muon", sources)).toBeNull();
    expect(sourceLabel("acme", sources)).toBe("Acme Market");
    expect(sourceLabel("gone", sources)).toBe("gone");
  });

  it("puts recommendations, then featured entries first, unless searching", () => {
    const entries = [entry("a"), entry("b", { featured: true }), entry("c"), entry("d", { installed: "1.0.0" })];
    const sections = marketplaceSections(entries, ["c", "d"], false);
    expect(sections.recommended.map((e) => e.id)).toEqual(["c"]);
    expect(sections.featured.map((e) => e.id)).toEqual(["b"]);
    expect(sections.rest.map((e) => e.id)).toEqual(["a", "d"]);
    expect(marketplaceSections(entries, ["c"], true).rest).toHaveLength(4);
  });

  it("accepts https sources and localhost over http only", () => {
    expect(sourceUrlProblem("https://market.acme.dev")).toBeNull();
    expect(sourceUrlProblem("http://localhost:4500")).toBeNull();
    expect(sourceUrlProblem("http://market.acme.dev")).toBe("Sources must use https");
    expect(sourceUrlProblem("market.acme.dev")).toMatch(/full URL/);
  });

  it("labels install progress", () => {
    expect(installLabel("downloading", 42, 100)).toBe("Downloading 42%");
    expect(installLabel("downloading", 0, 0)).toBe("Downloading");
    expect(installLabel("verifying", 0, 0)).toBe("Verifying");
  });
});

describe("versions", () => {
  const version = (v: string, overrides: { compatible?: boolean; yanked?: boolean } = {}) => ({
    version: v,
    engines: ">=2.0",
    compatible: true,
    publishedAt: "2026-12-01T00:00:00Z",
    size: 0,
    yanked: false,
    ...overrides,
  });

  it("never offers yanked or incompatible versions", () => {
    const versions = [version("3.0.0", { compatible: false }), version("2.1.0"), version("2.0.1", { yanked: true }), version("2.0.0")];
    expect(otherInstallableVersions(versions, "2.1.0")).toEqual(["2.0.0"]);
  });

  it("notes yanked, installed and incompatible versions", () => {
    expect(versionNote(version("1.0.0", { yanked: true }), null)).toBe("Yanked");
    expect(versionNote(version("1.0.0", { yanked: true }), "1.0.0")).toBe("Installed · Yanked");
    expect(versionNote(version("1.0.0", { compatible: false }), null)).toBe("Needs Muon >=2.0");
    expect(versionNote(version("1.0.0"), "1.0.0")).toBe("Installed");
    expect(versionNote(version("1.0.0"), null)).toBe("");
  });
});
