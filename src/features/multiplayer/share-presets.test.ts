import { describe, expect, it } from "vitest";
import type { SharingPreset, TeamInfo } from "@/lib/protocol";
import { applyPreset, FALLBACK_SETTINGS, initialForm, orderPresets, shareSettings, teamDefaults, withValue } from "./share-presets";

const DAY = 24 * 3_600_000;

const pair: SharingPreset = {
  id: "muon.sharing/pair",
  extensionId: "muon.sharing",
  title: "Pair with someone",
  description: "One person.",
  role: "collaborator",
  expiresIn: DAY,
  uses: 1,
  turns: "members",
  floor: "autoEdit",
};
const demo: SharingPreset = {
  id: "muon.sharing/demo",
  extensionId: "muon.sharing",
  title: "Demo or class",
  description: "On this Mac's keys.",
  role: "collaborator",
  expiresIn: 3_600_000,
  uses: 30,
  turns: "host",
  floor: "ask",
  dailyBudget: 2,
};
const review: SharingPreset = { id: "muon.sharing/review", extensionId: "muon.sharing", title: "Review only", description: "Comment.", role: "commenter", expiresIn: 7 * DAY, uses: 10 };
const acme: SharingPreset = { id: "acme.team/acme-default", extensionId: "acme.team", title: "Acme colleagues", description: "Colleagues.", role: "collaborator", expiresIn: 30 * DAY, uses: 20 };

const team: TeamInfo = {
  id: "acme.team/acme",
  extensionId: "acme.team",
  name: "Acme",
  relays: ["wss://relay.acme.dev"],
  servers: [],
  presets: ["acme.team/acme-default"],
  policy: { turns: "members", floor: "ask", dailyBudget: 10 },
};

describe("share presets", () => {
  it("lists a team's presets first, then the rest as extensions list them", () => {
    expect(orderPresets([pair, demo, acme], [team]).map((p) => p.id)).toEqual(["acme.team/acme-default", "muon.sharing/pair", "muon.sharing/demo"]);
    expect(orderPresets([pair, demo], []).map((p) => p.id)).toEqual(["muon.sharing/pair", "muon.sharing/demo"]);
    // A team naming a preset that isn't there (its extension is off in this project) adds nothing.
    expect(orderPresets([pair], [team]).map((p) => p.id)).toEqual(["muon.sharing/pair"]);
  });

  it("starts at the least access, with the team's defaults over the settings'", () => {
    expect(initialForm({}, FALLBACK_SETTINGS)).toEqual({ preset: null, role: "viewer", expires: DAY, uses: 1, turns: "members", floor: "autoEdit", dailyBudget: 5 });
    expect(initialForm(teamDefaults([team]), FALLBACK_SETTINGS)).toMatchObject({ floor: "ask", dailyBudget: 10 });
  });

  it("fills every field from a preset", () => {
    expect(applyPreset(demo, {}, FALLBACK_SETTINGS)).toEqual({ preset: "muon.sharing/demo", role: "collaborator", expires: 3_600_000, uses: 30, turns: "host", floor: "ask", dailyBudget: 2 });
    expect(applyPreset(pair, {}, FALLBACK_SETTINGS)).toMatchObject({ role: "collaborator", uses: 1, turns: "members", floor: "autoEdit" });
  });

  it("takes what a preset leaves out from the team, then the settings, not from the last pick", () => {
    const form = applyPreset(review, teamDefaults([team]), { floor: "autoEdit", dailyBudget: 3 });
    expect(form).toMatchObject({ role: "commenter", uses: 10, turns: "members", floor: "ask", dailyBudget: 10 });
    expect(applyPreset(review, {}, { floor: "autoEdit", dailyBudget: 3 })).toMatchObject({ floor: "autoEdit", dailyBudget: 3 });
  });

  it("reads the settings' defaults, ignoring what the dialog can't offer", () => {
    expect(shareSettings({ "multiplayer.defaultFloor": "ask", "multiplayer.defaultDailyBudget": 3 })).toEqual({ floor: "ask", dailyBudget: 3 });
    expect(shareSettings({ "multiplayer.defaultFloor": "fullAuto" })).toEqual(FALLBACK_SETTINGS);
    expect(shareSettings(undefined)).toEqual(FALLBACK_SETTINGS);
  });

  it("offers a preset's own value in the adjust menus", () => {
    expect(withValue([1, 5, 10], 7)).toEqual([1, 5, 7, 10]);
    expect(withValue([1, 5, 10], 5)).toEqual([1, 5, 10]);
  });
});
