import { describe, expect, it } from "vitest";
import type { InvitePreview, RunnerProfile, RunnerSummary, TeamInfo } from "@/lib/protocol";
import { canAdd, choiceLines, defaultProfile, ownerInviteProblem, reduceAddRunner, setupCommands, START, type AddRunnerStep } from "./add-runner";

const profile = (id: string, title: string): RunnerProfile => ({
  id: `muon.runners/${id}`,
  extensionId: "muon.runners",
  title,
  description: "",
  turns: "host",
  sandbox: false,
  listed: false,
  providers: [],
  relays: [],
});

const ownerInvite: InvitePreview = { byCode: false, hostName: "build-box", role: "owner", inviter: "ana", expires: 1 };
const runner: RunnerSummary = { id: "r_1", name: "build-box", url: "ws://127.0.0.1:7390/chamber", local: false, isDefault: false, state: "connected", kind: "own" };

describe("reduceAddRunner", () => {
  it("goes from the choices to each way in, and back", () => {
    expect(reduceAddRunner(START, { type: "choose", choice: "server" })).toEqual({ kind: "server" });
    expect(reduceAddRunner(START, { type: "choose", choice: "team" })).toEqual({ kind: "join" });
    expect(reduceAddRunner(START, { type: "choose", choice: "thisMac" })).toEqual({ kind: "thisMac" });
    const older = reduceAddRunner({ kind: "server" }, { type: "older" });
    expect(older).toEqual({ kind: "older" });
    expect(reduceAddRunner(older, { type: "back" })).toEqual({ kind: "server" });
    expect(reduceAddRunner({ kind: "server" }, { type: "back" })).toEqual(START);
  });

  it("waits with the code, then shows the runner, or why it wasn't let in", () => {
    const waiting = reduceAddRunner({ kind: "server" }, { type: "redeemed", status: { runner: "r_1", code: "482 913", expires: 1 }, to: "build-box" });
    expect(waiting).toEqual<AddRunnerStep>({ kind: "waiting", code: "482 913", runner: "r_1", to: "build-box" });
    expect(reduceAddRunner(waiting, { type: "added", runner })).toEqual({ kind: "added", runner });
    expect(reduceAddRunner(waiting, { type: "failed", message: "Turned away." })).toEqual({ kind: "refused", message: "Turned away." });
    // A failure before anything was sent stays on the form, which shows the error.
    expect(reduceAddRunner({ kind: "server" }, { type: "failed", message: "Unreachable." })).toEqual({ kind: "server" });
  });
});

describe("the server step", () => {
  it("installs, then runs up with the picked profile", () => {
    const profiles = [profile("personal", "Personal server"), profile("team", "Team server")];
    expect(defaultProfile(profiles)?.id).toBe("muon.runners/personal");
    expect(defaultProfile([])).toBeNull();
    const [install, up] = setupCommands(profiles[1]);
    expect(install).toBe(
      "curl -fsSL https://github.com/tobischw/muon/releases/latest/download/install-runner.sh -o install-runner.sh && sh install-runner.sh",
    );
    expect(up).toBe("muon-runner up --profile muon.runners/team");
    expect(setupCommands(null)[1]).toBe("muon-runner up");
  });

  it("takes only an owner invite, as a link", () => {
    expect(ownerInviteProblem(null)).toBeNull();
    expect(ownerInviteProblem(ownerInvite)).toBeNull();
    expect(ownerInviteProblem({ ...ownerInvite, role: "collaborator", projectName: "shop-app" })).toMatch(/Join a project/);
    expect(ownerInviteProblem({ byCode: true })).toMatch(/whole link/);
    expect(ownerInviteProblem({ ...ownerInvite, problem: "expired" })).toMatch(/expired/);
    expect(canAdd(ownerInvite, "Studio", false)).toBe(true);
    expect(canAdd(ownerInvite, " ", false)).toBe(false);
    expect(canAdd(ownerInvite, "Studio", true)).toBe(false);
    expect(canAdd(null, "Studio", false)).toBe(false);
  });
});

describe("choiceLines", () => {
  it("names the installed teams that have servers", () => {
    const acme: TeamInfo = {
      id: "acme.team/acme",
      extensionId: "acme.team",
      name: "Acme",
      relays: [],
      servers: [{ name: "Acme build server", url: "wss://muon.acme.dev/chamber", hostKey: "k" }],
      presets: [],
      policy: {},
    };
    expect(choiceLines([]).map((c) => c.title)).toEqual(["A server I control", "My team's server", "This Mac"]);
    expect(choiceLines([])[1].line).toBe("Paste the link your team gave you.");
    expect(choiceLines([acme])[1].line).toBe("Pick one of Acme's servers, or paste a link.");
  });
});
