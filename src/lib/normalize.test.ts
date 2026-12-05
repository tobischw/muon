import { describe, expect, it } from "vitest";
import * as current from "./__fixtures__/protocol/summaries";
import {
  normalizeContributions,
  normalizeExtensionDetail,
  normalizeExtensionList,
  normalizeExternalAgent,
  normalizeHookFile,
  normalizeMcpServer,
  normalizeProcess,
  normalizeProvider,
  withDefaults,
} from "./normalize";
import type { ExtensionDetail, ExtensionList, ExtensionSummary, UiContributions } from "./protocol";

/** `value` as an engine built before `fields` existed would send it. */
function older<T extends object>(value: T, ...fields: (keyof T)[]): T {
  const copy = structuredClone(value);
  for (const field of fields) delete copy[field];
  return copy;
}

describe("withDefaults", () => {
  it("fills missing and null keys and keeps the rest", () => {
    const value = { a: [1], b: undefined as number[] | undefined, c: null as string[] | null, d: "kept" };
    expect(withDefaults(value, { a: [], b: [], c: [] })).toEqual({ a: [1], b: [], c: [], d: "kept" });
  });

  it("doesn't change its argument", () => {
    const value: { list?: number[] } = {};
    withDefaults(value, { list: [] });
    expect(value).toEqual({});
  });
});

describe("normalizers", () => {
  it("leave what a current engine sends as it is", () => {
    expect(normalizeMcpServer(current.mcpServerStatus)).toEqual(current.mcpServerStatus);
    expect(normalizeProcess(current.processInfo)).toEqual(current.processInfo);
    expect(normalizeProvider(current.providerSummary)).toEqual(current.providerSummary);
    expect(normalizeExternalAgent(current.externalAgentSummary)).toEqual(current.externalAgentSummary);
  });

  it("give an MCP server from an older engine its details", () => {
    expect(normalizeMcpServer(older(current.mcpServerStatus, "details")).details).toEqual([]);
  });

  it("give a hook file its hooks", () => {
    const file = normalizeHookFile(older({ file: ".claude/settings.json", hooks: [], state: "approved" as const }, "hooks"));
    expect(file.hooks).toEqual([]);
  });

  it("give a process its ports", () => {
    const process = normalizeProcess(older(current.processInfo, "ports", "callId", "background"));
    expect(process).toMatchObject({ ports: [], callId: null, background: false });
  });

  it("give a provider its models", () => {
    expect(normalizeProvider(older(current.providerSummary, "models", "extensionId"))).toMatchObject({ models: [], extensionId: null });
  });

  it("fill each extension in a list, and an update's permissions", () => {
    const extension: ExtensionSummary = {
      ...older(current.extensionSummary as ExtensionSummary, "categories", "problems", "runtimeProblems", "contributes", "pendingPermissions"),
      update: older({ version: "2.0.0", newPermissions: [] }, "newPermissions"),
    };
    const list = normalizeExtensionList(older({ ...current.extensionList, extensions: [extension] } as ExtensionList, "recommended"));
    expect(list.recommended).toEqual([]);
    expect(list.extensions[0]).toMatchObject({
      categories: [],
      problems: [],
      runtimeProblems: [],
      contributes: [],
      pendingPermissions: [],
      update: { version: "2.0.0", newPermissions: [] },
    });
  });

  it("fill an extension's detail and its contribution summary", () => {
    const detail = {
      ...older(current.extensionSummary, "contributes"),
      readme: null,
      changelog: null,
      contributions: { skills: [] },
    } as unknown as ExtensionDetail;
    const filled = normalizeExtensionDetail(detail);
    expect(filled.contributes).toEqual([]);
    expect(filled.capabilities).toEqual([]);
    expect(filled.contributions.hooks).toEqual([]);
    expect(filled.contributions.main).toBeNull();
  });

  it("fill UI contributions", () => {
    const contributions = normalizeContributions({ generation: 3 } as UiContributions);
    expect(contributions).toMatchObject({ generation: 3, panels: [], mains: [], granted: {} });
  });

  it("give an external agent a file policy, filling a partial one", () => {
    expect(normalizeExternalAgent(older(current.externalAgentSummary, "files", "enabled"))).toMatchObject({
      enabled: true,
      files: { access: "ask", globs: [], userGlobs: [] },
    });
    const partial = { ...current.externalAgentSummary, files: older(current.externalAgentSummary.files, "userGlobs", "declaredGlobs") };
    expect(normalizeExternalAgent(partial).files).toMatchObject({ userGlobs: [], declaredGlobs: [] });
  });
});
