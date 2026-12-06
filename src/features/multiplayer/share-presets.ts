// The share dialog's presets (docs/multiplayer/ux.md §3, teams.md): which ones it lists, in what
// order, and the fields picking one fills in. Pure.
import type { JsonValue, PermissionMode, Role, SharingPreset, TeamInfo, TeamPolicy, TurnMode } from "@/lib/protocol";
import { DEFAULT_EXPIRY } from "./invites";

/** Everything the dialog sends: the invite's terms and, for a first share, the project's. */
export interface ShareForm {
  /** The preset the fields came from; null once nothing was picked yet. */
  preset: string | null;
  role: Role;
  /** Milliseconds. */
  expires: number;
  uses: number;
  turns: TurnMode;
  floor: PermissionMode;
  /** US dollars a day per person, when turns use this Mac's keys. */
  dailyBudget: number;
}

/** What the settings say when neither a preset nor a team does. */
export interface ShareSettings {
  floor: PermissionMode;
  dailyBudget: number;
}

export const FALLBACK_SETTINGS: ShareSettings = { floor: "autoEdit", dailyBudget: 5 };

/** `multiplayer.defaultFloor` and `multiplayer.defaultDailyBudget` from the settings' values. */
export function shareSettings(values: Readonly<Record<string, JsonValue | undefined>> | undefined): ShareSettings {
  const floor = values?.["multiplayer.defaultFloor"];
  const budget = values?.["multiplayer.defaultDailyBudget"];
  return {
    floor: floor === "ask" || floor === "autoEdit" ? floor : FALLBACK_SETTINGS.floor,
    dailyBudget: typeof budget === "number" ? budget : FALLBACK_SETTINGS.dailyBudget,
  };
}

/** The teams' presets first, in the order teams list them, then every other preset as extensions list it. */
export function orderPresets(presets: readonly SharingPreset[], teams: readonly TeamInfo[]): SharingPreset[] {
  const byId = new Map(presets.map((p) => [p.id, p]));
  const first = teams.flatMap((t) => t.presets).flatMap((id) => byId.get(id) ?? []);
  const seen = new Set<string>();
  return [...first, ...presets].filter((p) => !seen.has(p.id) && seen.add(p.id));
}

/** Each default from the first team that sets it. */
export function teamDefaults(teams: readonly TeamInfo[]): TeamPolicy {
  const pick = <K extends keyof TeamPolicy>(key: K) => teams.map((t) => t.policy[key]).find((v) => v !== undefined);
  return { turns: pick("turns"), floor: pick("floor"), dailyBudget: pick("dailyBudget") };
}

/** The dialog before anything is picked: the least access (a viewer, for a day), the team's defaults, then the settings'. */
export function initialForm(team: TeamPolicy, settings: ShareSettings): ShareForm {
  return {
    preset: null,
    role: "viewer",
    expires: DEFAULT_EXPIRY,
    uses: 1,
    turns: team.turns ?? "members",
    floor: team.floor ?? settings.floor,
    dailyBudget: team.dailyBudget ?? settings.dailyBudget,
  };
}

/** Every field as `preset` says; what it leaves out goes back to the defaults. */
export function applyPreset(preset: SharingPreset, team: TeamPolicy, settings: ShareSettings): ShareForm {
  const base = initialForm(team, settings);
  return {
    preset: preset.id,
    role: preset.role,
    expires: preset.expiresIn,
    uses: preset.uses,
    turns: preset.turns ?? base.turns,
    floor: preset.floor ?? base.floor,
    dailyBudget: preset.dailyBudget ?? base.dailyBudget,
  };
}

/** `options` with `value` added, sorted, when a preset picked one the list doesn't have. */
export function withValue(options: readonly number[], value: number): number[] {
  return options.includes(value) ? [...options] : [...options, value].sort((a, b) => a - b);
}

export const USES_OPTIONS: readonly number[] = [1, 5, 10, 20, 30, 50, 100];
export const BUDGET_OPTIONS: readonly number[] = [1, 2, 5, 10, 20];

export const FLOOR_LABEL: Record<"autoEdit" | "ask", string> = {
  autoEdit: "Commands",
  ask: "Edits and commands",
};

export function usesLabel(uses: number): string {
  return uses === 1 ? "1 person" : `Up to ${uses} people`;
}
