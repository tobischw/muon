import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({ extensionProjects: vi.fn(async (_id: string): Promise<string[]> => []) }));
vi.mock("@/lib/api", () => ({ api }));

const { forgetProjectScopes, inScope, knownProjectScope, projectScope } = await import("./project-scope");

beforeEach(() => {
  forgetProjectScopes();
  vi.clearAllMocks();
});

describe("project scope", () => {
  it("shows only the projects the engine says the extension is on in", async () => {
    api.extensionProjects.mockResolvedValue(["p"]);
    const scope = await projectScope("acme.watch");
    expect(inScope(scope, "p")).toBe(true);
    expect(inScope(scope, "q")).toBe(false);
    expect(inScope(undefined, "p")).toBe(false);
  });

  it("asks once, and again only after a change", async () => {
    api.extensionProjects.mockResolvedValue(["p"]);
    await Promise.all([projectScope("acme.once"), projectScope("acme.once")]);
    await projectScope("acme.once");
    expect(api.extensionProjects).toHaveBeenCalledTimes(1);

    api.extensionProjects.mockResolvedValue([]);
    forgetProjectScopes();
    expect(knownProjectScope("acme.once")).toBeUndefined();
    const scope = await projectScope("acme.once");
    expect(inScope(scope, "p")).toBe(false);
    expect(knownProjectScope("acme.once")).toBe(scope);
  });

  it("shows nothing when the engine can't say", async () => {
    api.extensionProjects.mockRejectedValue(new Error("no such extension"));
    expect((await projectScope("acme.gone")).size).toBe(0);
  });

  it("drops an answer that a change overtook", async () => {
    let answer: (projects: string[]) => void = () => {};
    api.extensionProjects.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
    const stale = projectScope("acme.late");
    api.extensionProjects.mockResolvedValue(["q"]);
    forgetProjectScopes();
    answer(["p"]);
    await stale;
    const scope = await projectScope("acme.late");
    expect([...scope]).toEqual(["q"]);
  });
});
