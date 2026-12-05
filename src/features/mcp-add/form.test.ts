import { describe, expect, it } from "vitest";
import { addFromForm, emptyForm, formFromEntry, formProblem, namedSecrets } from "./form";

describe("the add-server form", () => {
  it("turns a command line and env into a stdio entry, secrets into references", () => {
    const form = {
      ...emptyForm(),
      name: "github",
      commandLine: `npx -y "@modelcontextprotocol/server-github"`,
      rows: [
        { key: "GITHUB_TOKEN", value: "ghp_secret", secret: true },
        { key: "MODE", value: "dev", secret: false },
        { key: "", value: "", secret: false },
      ],
    };
    expect(addFromForm(form)).toEqual({
      add: {
        name: "github",
        scope: "project",
        server: { command: "npx", args: ["-y", "@modelcontextprotocol/server-github"], env: { GITHUB_TOKEN: "${secret:GITHUB_TOKEN}", MODE: "dev" } },
        secrets: { GITHUB_TOKEN: "ghp_secret" },
      },
    });
    expect(formProblem(form)).toBeNull();
  });

  it("turns a URL and headers into an http entry", () => {
    const form = {
      ...emptyForm("allProjects"),
      name: "linear",
      transport: "http" as const,
      url: " https://mcp.linear.app/mcp ",
      rows: [{ key: "X-Api-Key", value: "k1", secret: true }],
    };
    expect(addFromForm(form)).toEqual({
      add: {
        name: "linear",
        scope: "allProjects",
        server: { type: "http", url: "https://mcp.linear.app/mcp", headers: { "X-Api-Key": "${secret:X-Api-Key}" } },
        secrets: { "X-Api-Key": "k1" },
      },
    });
  });

  it("says what's missing before saving", () => {
    expect(formProblem(emptyForm())).toBe("Enter the command");
    expect(formProblem({ ...emptyForm(), commandLine: "uvx x" })).toBe("Name it");
    expect(formProblem({ ...emptyForm(), name: "x", commandLine: `uvx "x` })).toBe("A quote isn’t closed");
    const twice = { ...emptyForm(), name: "x", commandLine: "x", rows: [{ key: "A", value: "1", secret: false }, { key: "A", value: "2", secret: false }] };
    expect(formProblem(twice)).toBe("A is listed twice");
    expect(formProblem({ ...emptyForm(), name: "x", commandLine: "x", rows: [{ key: "", value: "v", secret: false }] })).toBe("Name the variable");
    expect(formProblem({ ...emptyForm(), name: "x", commandLine: "x", rows: [{ key: "T", value: "", secret: true }] })).toBe("Enter T");
  });

  it("fills in from a proposal, asking for each secret it names", () => {
    const form = formFromEntry(
      "linear",
      { type: "http", url: "https://mcp.linear.app/mcp", headers: { Authorization: "Bearer ${secret:LINEAR_TOKEN}", "X-Key": "${secret:X-Key}" } },
      "allProjects",
      false,
    );
    expect(form.transport).toBe("http");
    expect(form.rows).toEqual([
      { key: "Authorization", value: "Bearer ${secret:LINEAR_TOKEN}", secret: false },
      { key: "X-Key", value: "", secret: true },
    ]);
    expect(namedSecrets(form)).toEqual(["LINEAR_TOKEN"]);
    expect(formProblem({ ...form, rows: [form.rows[0], { ...form.rows[1], value: "k" }] })).toBe("Enter LINEAR_TOKEN");
    const filled = { ...form, rows: [form.rows[0], { ...form.rows[1], value: "k" }], secretValues: { LINEAR_TOKEN: "lin_1" } };
    expect(formProblem(filled)).toBeNull();
    const result = addFromForm(filled);
    expect("add" in result && result.add.secrets).toEqual({ "X-Key": "k", LINEAR_TOKEN: "lin_1" });
  });

  it("keeps pasted credentials out of the definition", () => {
    const form = formFromEntry("gh", { command: "npx", args: ["-y", "server-github"], env: { GITHUB_TOKEN: "ghp_1", MODE: "dev" } }, "project", true);
    expect(form.commandLine).toBe("npx -y server-github");
    expect(form.rows).toEqual([
      { key: "GITHUB_TOKEN", value: "ghp_1", secret: true },
      { key: "MODE", value: "dev", secret: false },
    ]);
  });
});
