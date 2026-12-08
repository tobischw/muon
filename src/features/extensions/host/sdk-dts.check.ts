// Compile-time check (run by tsc) that the SDK's hand-written muon.d.ts describes the same shapes
// as the host's contract. A mismatch fails the build, naming the type.
import type * as Sdk from "../../../../src-tauri/extension-sdk/muon";
import type * as Host from "@/lib/extension-host-api";
import type * as Protocol from "@/lib/protocol";

/** `true` when A and B accept the same values; otherwise the pair, so the error shows both. */
type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : [A, B]) : [A, B];

export const shapes: {
  frameContext: Same<Sdk.FrameContext, Host.FrameContext>;
  theme: Same<Sdk.ThemeState, Host.ThemeState>;
  agentSummary: Same<Sdk.AgentSummary, Host.AgentSummary>;
  waitingFor: Same<Sdk.WaitingFor, Host.WaitingFor>;
  question: Same<Sdk.Question, Protocol.Question>;
  configurableOptions: Same<Sdk.ConfigurableOptions, Host.ConfigurableOptions>;
  agentEvent: Same<Sdk.AgentEventLite, Host.AgentEventLite>;
  transcript: Same<Sdk.TranscriptItem, Host.TranscriptItem>;
  runtimeCommand: Same<Sdk.RuntimeCommand, Host.RuntimeCommand>;
  toastAction: Same<Sdk.ToastAction, Host.ToastAction>;
  pickItem: Same<Sdk.PickItem, Host.PickItem>;
  mergeState: Same<Sdk.MergeState, Protocol.MergeState>;
  errorCode: Same<Sdk.MuonErrorCode, Host.HostErrorCode>;
  task: Same<Sdk.Task, Protocol.Task>;
  taskOp: Same<Sdk.TaskOp, Protocol.TaskOp>;
  questionAnswer: Same<Sdk.QuestionAnswer, Protocol.QuestionAnswer>;
  permissionDecision: Same<Sdk.PermissionDecision, Protocol.PermissionDecision>;
  agentOptions: Same<Sdk.AgentOptions, Protocol.AgentOptions>;
  hookEvent: Same<Sdk.HookEvent, Protocol.HookEvent>;
  fetchResponse: Same<Sdk.FetchResponse, Protocol.FetchResponse>;
  commandOutput: Same<Sdk.CommandOutput, Protocol.ExtensionCommandOutput>;
} = {
  frameContext: true,
  theme: true,
  agentSummary: true,
  waitingFor: true,
  question: true,
  configurableOptions: true,
  agentEvent: true,
  transcript: true,
  runtimeCommand: true,
  toastAction: true,
  pickItem: true,
  mergeState: true,
  errorCode: true,
  task: true,
  taskOp: true,
  questionAnswer: true,
  permissionDecision: true,
  agentOptions: true,
  hookEvent: true,
  fetchResponse: true,
  commandOutput: true,
};
