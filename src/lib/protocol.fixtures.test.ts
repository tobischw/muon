// Checks the generated wire types (protocol.generated.ts, via protocol.ts) against what the Rust
// engine serializes. The fixtures are generated from crates/muon-protocol/src/protocol.rs by
// crates/muon-protocol/tests/protocol_fixtures.rs; each ends in `satisfies <TsType>`, so `tsc` rejects
// tags and fields the types get wrong. These tests catch the same drift at runtime, and also
// cases the types have that Rust no longer sends.
import { describe, expect, it } from "vitest";

import { agentEvents } from "./__fixtures__/protocol/agent-events";
import { engineEvents } from "./__fixtures__/protocol/engine-events";
import { projectEvents } from "./__fixtures__/protocol/project-events";
import * as summaries from "./__fixtures__/protocol/summaries";
import type {
  AgentEvent,
  AgentInfo,
  EngineEvent,
  ExtensionSummary,
  ExternalAgentSummary,
  MarketplaceQuery,
  ProcessInfo,
  Project,
  ProjectEvent,
  ProjectPolicy,
  ProviderSummary,
} from "./protocol";

/** Every key of `T`, optional ones included. An object literal of this type must list each exactly once. */
type AllKeys<T> = { [K in keyof Required<T>]: true };

// Each union case once: a missing or unknown tag fails to compile, and the tests below fail when
// Rust sends a tag that isn't here.
const AGENT_EVENT_TAGS: Record<AgentEvent["type"], true> = {
  spawned: true,
  status: true,
  configured: true,
  userMessage: true,
  thinkingDelta: true,
  textDelta: true,
  toolStarted: true,
  toolFinished: true,
  cited: true,
  permissionRequested: true,
  permissionResolved: true,
  usage: true,
  checkpoint: true,
  notice: true,
  turnInterrupted: true,
  retrying: true,
  stepRestarted: true,
  approvalsPending: true,
  deleted: true,
  noteLeft: true,
  notesRead: true,
  widgetShown: true,
  widgetSubmitted: true,
  widgetCommandRan: true,
  widgetDismissed: true,
  messageQueued: true,
  messageDelivered: true,
  messageCancelled: true,
  questionAsked: true,
  questionAnswered: true,
  artifactDeleted: true,
  fileFocused: true,
  fileDiscarded: true,
  pinned: true,
  retitled: true,
  archived: true,
  movedToFolder: true,
  compacted: true,
  contextUsed: true,
  modelCall: true,
  tasksChanged: true,
  stepsCollapsed: true,
  nextStepsSuggested: true,
  hookRan: true,
  processUpdated: true,
  terminalShared: true,
  participantJoined: true,
  participantLeft: true,
  mentionSent: true,
  externalReplyStarted: true,
  externalMessage: true,
  externalFilesRequested: true,
  externalFilesResolved: true,
  externalFilesSent: true,
  scheduled: true,
  scheduleChanged: true,
  scheduleBlocked: true,
  scheduleFired: true,
  scheduleProposed: true,
  scheduleProposalResolved: true,
  reminderSet: true,
  reminderFired: true,
  reminderCancelled: true,
  problemReported: true,
  mcpServerProposed: true,
  mcpServerProposalResolved: true,
  layoutSuggested: true,
  layoutShared: true,
  memoryChanged: true,
  commented: true,
  commentRemoved: true,
  fileEdited: true,
  waitingForBudget: true,
  turnPaused: true,
  turnResumed: true,
  turnTakenOver: true,
  turnWaiting: true,
  scheduleRunMissed: true,
  finished: true,
  mergeChecked: true,
  conflictsSentToAgent: true,
  mergeRequested: true,
  mergeRequestEnded: true,
};

const ENGINE_EVENT_TAGS: Record<EngineEvent["type"], true> = {
  modelsChanged: true,
  extensionsChanged: true,
  providerLimitsChanged: true,
  extensionInstallProgress: true,
  extensionProblem: true,
  mcpServersChanged: true,
  memoryChanged: true,
  skillsChanged: true,
  contextChanged: true,
  marketplacesChanged: true,
  processOutput: true,
  foldersChanged: true,
  recurringSchedulesChanged: true,
  filesChanged: true,
  extensionHookCall: true,
  externalDelta: true,
  runtimeSetup: true,
  runnerStatus: true,
  presence: true,
  projectEvent: true,
  waiting: true,
  waitingEnded: true,
  turnOffer: true,
  hostNotice: true,
};

const PROJECT_EVENT_TAGS: Record<ProjectEvent["type"], true> = {
  shared: true,
  unshared: true,
  memberJoined: true,
  memberLeft: true,
  memberRemoved: true,
  roleChanged: true,
  deviceAdded: true,
  deviceRevoked: true,
  inviteCreated: true,
  inviteRevoked: true,
  policyChanged: true,
  hostRenamed: true,
  avatarChanged: true,
  foldersChanged: true,
  recurringSchedulesChanged: true,
};

function tagsOf(events: readonly { type: string }[]): string[] {
  return events.map((event) => event.type).sort();
}

describe("protocol fixtures from Rust", () => {
  it("has one sample per AgentEvent case, and TS knows every Rust case", () => {
    expect(tagsOf(agentEvents)).toEqual(Object.keys(AGENT_EVENT_TAGS).sort());
  });

  it("has one sample per EngineEvent case, and TS knows every Rust case", () => {
    expect(tagsOf(engineEvents)).toEqual(Object.keys(ENGINE_EVENT_TAGS).sort());
  });

  it("has one sample per ProjectEvent case, and TS knows every Rust case", () => {
    expect(tagsOf(projectEvents.map((envelope) => envelope.event))).toEqual(Object.keys(PROJECT_EVENT_TAGS).sort());
  });

  // The Rust samples fill every optional field, so their keys are exactly the TS type's.
  const summaryKeys: [string, object, object][] = [
    ["AgentInfo", summaries.agentInfo, {
      id: true, parentId: true, rootId: true, projectId: true, kind: true, title: true, color: true,
      options: true, cwd: true, branch: true, forkedFrom: true, createdAt: true, updatesContext: true,
      runner: true, startedBy: true,
    } satisfies AllKeys<AgentInfo>],
    ["ProjectPolicy", summaries.projectPolicy, {
      turns: true, awayRuns: true, floor: true, selfApprove: true, inviteMaxRole: true, budgets: true,
      keepCopies: true, allowGitFetch: true, shell: true, discoverable: true, description: true,
    } satisfies AllKeys<ProjectPolicy>],
    ["Project", summaries.project, {
      id: true, name: true, path: true, isGit: true, defaultModel: true,
    } satisfies AllKeys<Project>],
    ["ProviderSummary", summaries.providerSummary, {
      id: true, name: true, api: true, builtIn: true, path: true, keyStatus: true, keyEnv: true,
      keyCommand: true, error: true, models: true, extensionId: true, local: true, tiers: true,
    } satisfies AllKeys<ProviderSummary>],
    ["ExtensionSummary", summaries.extensionSummary, {
      id: true, version: true, displayName: true, description: true, icon: true, categories: true,
      source: true, status: true, enabledGlobally: true, projectOverride: true, problems: true,
      runtimeProblems: true, update: true, reloadedAt: true, pendingPermissions: true, byOrganization: true,
      contributes: true, guardOff: true,
    } satisfies AllKeys<ExtensionSummary>],
    ["MarketplaceQuery", summaries.marketplaceQuery, {
      text: true, category: true, contributes: true, source: true, installedOnly: true,
      compatibleOnly: true, sort: true, cursor: true, pageSize: true,
    } satisfies AllKeys<MarketplaceQuery>],
    ["ExternalAgentSummary", summaries.externalAgentSummary, {
      id: true, name: true, icon: true, color: true, description: true, source: true, url: true,
      share: true, extensionId: true, auth: true, takesToken: true, files: true, agentInitiated: true,
      enabled: true, file: true, credential: true, card: true,
    } satisfies AllKeys<ExternalAgentSummary>],
    ["ProcessInfo", summaries.processInfo, {
      id: true, agentId: true, threadId: true, callId: true, command: true, cwd: true, background: true,
      terminal: true, shared: true, openedBy: true, foreground: true, pid: true, startedAt: true, endedAt: true, status: true,
      ports: true,
    } satisfies AllKeys<ProcessInfo>],
  ];

  it.each(summaryKeys)("%s has the same fields in Rust and TS", (_name, fixture, keys) => {
    expect(Object.keys(fixture).sort()).toEqual(Object.keys(keys).sort());
  });
});
