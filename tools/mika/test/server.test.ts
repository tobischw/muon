// Mika's A2A surface with a scripted replier: no network calls beyond localhost.
// Run: node --test tools/mika/test/
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { readMessage } from "../a2a.ts";
import { turnText } from "../prompt.ts";
import { ReplyError, type Replier, type ReplyRequest } from "../reply.ts";
import { startMika, type Mika } from "../server.ts";

/** What the fake replier does next, and every request it saw. */
let script: Replier;
const seen: ReplyRequest[] = [];
const replier: Replier = (request) => {
  seen.push(request);
  return script(request);
};

const speak = (...chunks: string[]) => async ({ onText }: ReplyRequest) => chunks.forEach(onText);

let mika: Mika;
before(async () => {
  mika = await startMika({ replier, port: 0 });
});
after(() => mika.close());

const CONTEXT_PART = {
  text: "[User] the cart test is flaky again\n[Agent] It fails when two events share a timestamp.\n[Agent · tool] Read file — collector/dedupe.go",
  mediaType: "text/plain",
  metadata: { muon: { part: "context" } },
};

function message(parts: object[], extra: object = {}, muon: object = {}) {
  return {
    messageId: "x_1",
    role: "ROLE_USER",
    parts,
    metadata: {
      muon: {
        thread: { id: "t_1", title: "Fix the flaky cart test" },
        participants: [{ id: "muon-samples.mika/mika", kind: "external", name: "Mika" }, { id: "river", kind: "external", name: "River" }],
        share: "full",
        ...muon,
      },
    },
    ...extra,
  };
}

const TABS_SOURCE = "export const tabs = [];\n";

/** A Muon continuation answering a file request, in the 1.0 dialect. */
function fileAnswer(taskId: string, contextId: string, files: { path: string; text: string }[], notSent: object[] = []) {
  return message(
    [
      { text: `Sent ${files.length} files.`, metadata: { muon: { part: "fileResponse" } } },
      { data: { muonFileResponse: { sent: files.map((f) => f.path), notSent } }, mediaType: "application/json" },
      ...files.map((f) => ({
        raw: Buffer.from(f.text).toString("base64"),
        filename: f.path,
        mediaType: "text/plain",
        metadata: { muon: { part: "file", path: f.path } },
      })),
    ],
    { taskId, contextId },
    { fileRequests: true },
  );
}

/** A replier that asks for the tabs store (when allowed), and answers once files arrive. */
const askForTabs = async ({ incoming, canRequestFiles, onText }: ReplyRequest) => {
  if (incoming.files.length > 0 || !canRequestFiles) return void onText("The store looks fine.");
  onText("Let me look at the tabs store.");
  return { paths: ["src/store/tabs.ts", "src/**/tabs*.test.ts"], reason: "To review the tabs store", resume: { round: 1 } };
};

async function rpc(method: string, params: object, headers: Record<string, string> = {}): Promise<Response> {
  return fetch(`${mika.origin}/a2a`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "A2A-Version": "1.0", Accept: "text/event-stream", ...headers },
    body: JSON.stringify({ jsonrpc: "2.0", id: "r_1", method, params }),
  });
}

/** The `result` of every SSE event in a finished stream. */
async function events(response: Response): Promise<any[]> {
  const text = await response.text();
  return text
    .split("\n\n")
    .filter((block) => block.startsWith("data: "))
    .map((block) => {
      const event = JSON.parse(block.slice("data: ".length));
      assert.equal(event.jsonrpc, "2.0");
      assert.equal(event.id, "r_1");
      return event.result;
    });
}

test("serves a v1.0 agent card and the avatar", async () => {
  const card = await (await fetch(`${mika.origin}/.well-known/agent-card.json`)).json();
  assert.equal(card.name, "Mika");
  assert.deepEqual(card.supportedInterfaces, [{ url: `${mika.origin}/a2a`, protocolBinding: "JSONRPC", protocolVersion: "1.0" }]);
  assert.equal(card.capabilities.streaming, true);
  assert.ok(card.defaultInputModes.includes("text/plain") && card.defaultInputModes.includes("application/pdf"));
  assert.deepEqual(card.defaultOutputModes, ["text/markdown"]);
  assert.ok(card.skills.length >= 3 && card.skills.every((s: any) => s.id && s.name && s.description && s.tags.length));
  assert.equal(card.iconUrl, `${mika.origin}/avatar.png`);

  // Spec-valid: every field A2A 1.0 requires, and caching headers for revalidation.
  for (const field of ["name", "description", "version", "supportedInterfaces", "capabilities", "defaultInputModes", "defaultOutputModes", "skills"]) {
    assert.ok(field in card, `card.${field} is required`);
  }
  assert.equal(card.provider.organization, "Muon (fictional)");
  assert.equal(card.capabilities.pushNotifications, false);
  assert.equal(card.capabilities.extendedAgentCard, false);
  assert.equal(card.securitySchemes, undefined);
  const head = await fetch(`${mika.origin}/.well-known/agent-card.json`);
  assert.equal(head.headers.get("cache-control"), "max-age=300");
  const etag = head.headers.get("etag")!;
  const again = await fetch(`${mika.origin}/.well-known/agent-card.json`, { headers: { "If-None-Match": etag } });
  assert.equal(again.status, 304);

  const avatar = await fetch(card.iconUrl);
  assert.equal(avatar.headers.get("content-type"), "image/png");
  const bytes = Buffer.from(await avatar.arrayBuffer());
  assert.deepEqual([...bytes.subarray(1, 4)], [...Buffer.from("PNG")]);
  assert.ok(bytes.length < 4096);
});

test("streams task, artifact chunks, then a completed status", async () => {
  script = speak("Priya ", "owns ", "`collector`.");
  const response = await rpc("SendStreamingMessage", { message: message([CONTEXT_PART, { text: "@Mika who owns this?" }]) });
  assert.equal(response.headers.get("content-type"), "text/event-stream");
  const [first, ...rest] = await events(response);

  const { id: taskId, contextId } = first.task;
  assert.match(taskId, /^task-/);
  assert.match(contextId, /^ctx-/);
  assert.equal(first.task.status.state, "TASK_STATE_WORKING");

  const updates = rest.slice(0, -1).map((r) => r.artifactUpdate);
  assert.equal(updates.length, 3);
  assert.deepEqual(updates.map((u) => u.append), [false, true, true]);
  assert.deepEqual(updates.map((u) => u.lastChunk), [false, false, true]);
  assert.ok(updates.every((u) => u.taskId === taskId && u.contextId === contextId && u.artifact.artifactId === updates[0].artifact.artifactId));
  assert.equal(updates.map((u) => u.artifact.parts[0].text).join(""), "Priya owns `collector`.");

  const { statusUpdate } = rest.at(-1);
  assert.equal(statusUpdate.taskId, taskId);
  assert.equal(statusUpdate.contextId, contextId);
  assert.equal(statusUpdate.status.state, "TASK_STATE_COMPLETED");
  assert.ok(!Number.isNaN(Date.parse(statusUpdate.status.timestamp)));
});

test("passes the thread transcript and the ask separately, and keeps history per context", async () => {
  script = speak("Sofia does.");
  seen.length = 0;
  const firstEvents = await events(await rpc("SendStreamingMessage", { message: message([CONTEXT_PART, { text: "@Mika who reviews rater changes?" }]) }));
  const contextId = firstEvents[0].task.contextId;
  const { incoming, history } = seen[0];
  assert.equal(incoming.transcript, CONTEXT_PART.text);
  assert.equal(incoming.ask, "@Mika who reviews rater changes?");
  assert.deepEqual(incoming.thread, { id: "t_1", title: "Fix the flaky cart test" });
  assert.deepEqual(history, []);

  const prompt = turnText(incoming, new Date("2026-12-07T12:00:00Z"));
  assert.match(prompt, /The conversation in the Muon thread "Fix the flaky cart test" so far:\n<muon_thread>\n\[User\] the cart test/);
  assert.match(prompt, /Also in this thread: River \(external agent\)\./);
  assert.match(prompt, /What's being asked of you now:\n<request>\n@Mika who reviews rater changes\?\n<\/request>$/);

  // A follow-up on the same context, in 0.3 dialect, sees the first exchange.
  script = speak("Yes.");
  const followUp = await events(await rpc("SendStreamingMessage", { message: { role: "user", contextId, parts: [{ kind: "text", text: "is she around today?" }] } }));
  assert.equal(followUp[0].task.contextId, contextId);
  assert.equal(seen[1].incoming.transcript, null);
  assert.deepEqual(seen[1].history, [
    { role: "user", text: "@Mika who reviews rater changes?" },
    { role: "assistant", text: "Sofia does." },
  ]);
});

test("reads parts leniently and refuses messages without text", () => {
  const parsed = readMessage({ message: { parts: [{ kind: "file", file: {} }, { kind: "text", text: " hi " }, { data: {} }] } });
  assert.equal(typeof parsed, "object");
  assert.equal((parsed as any).ask, "hi");
  assert.equal(typeof readMessage({ message: { parts: [CONTEXT_PART] } }), "string");
  assert.equal(typeof readMessage({}), "string");
});

test("SendMessage answers with the completed task and its artifact", async () => {
  script = speak("Tuesdays ", "and Thursdays.");
  const body = await (await rpc("SendMessage", { message: message([{ text: "When do we deploy?" }], { contextId: "ctx-mine" }) })).json();
  const { task } = body.result;
  assert.equal(task.contextId, "ctx-mine");
  assert.equal(task.status.state, "TASK_STATE_COMPLETED");
  assert.equal(task.artifacts[0].parts[0].text, "Tuesdays and Thursdays.");
});

test("a failed reply ends with TASK_STATE_FAILED and a status message", async () => {
  script = async () => {
    throw new ReplyError("Mika has no Anthropic API key.");
  };
  const results = await events(await rpc("SendStreamingMessage", { message: message([{ text: "hello" }]) }));
  assert.equal(results.length, 2);
  const { status } = results[1].statusUpdate;
  assert.equal(status.state, "TASK_STATE_FAILED");
  assert.equal(status.message.role, "ROLE_AGENT");
  assert.equal(status.message.parts[0].text, "Mika has no Anthropic API key.");
});

test("CancelTask aborts the reply and ends the stream canceled", async () => {
  let aborted = false;
  script = ({ signal, onText }) =>
    new Promise((_, reject) => {
      onText("Let me think");
      signal.addEventListener("abort", () => {
        aborted = true;
        reject(new Error("aborted"));
      });
    });
  const response = await rpc("SendStreamingMessage", { message: message([{ text: "a long one" }]) });
  const reader = response.body!.getReader();
  const decoder = new TextDecoder();
  let buffered = "";
  while (!buffered.includes("\n\n")) buffered += decoder.decode((await reader.read()).value, { stream: true });
  const taskId = JSON.parse(buffered.split("\n\n")[0].slice("data: ".length)).result.task.id;

  const cancel = await (await rpc("CancelTask", { id: taskId })).json();
  assert.equal(cancel.result.id, taskId);
  assert.equal(cancel.result.status.state, "TASK_STATE_CANCELED");
  assert.ok(aborted);

  for (let chunk = await reader.read(); !chunk.done; chunk = await reader.read()) buffered += decoder.decode(chunk.value, { stream: true });
  const last = JSON.parse(buffered.trim().split("\n\n").at(-1)!.slice("data: ".length)).result;
  assert.equal(last.statusUpdate.status.state, "TASK_STATE_CANCELED");

  const again = await (await rpc("CancelTask", { id: taskId })).json();
  assert.equal(again.error.code, -32002);
  assert.equal((await (await rpc("CancelTask", { id: "task-nope" })).json()).error.code, -32001);
});

test("unknown methods get -32601, bad JSON -32700", async () => {
  const body = await (await rpc("message/stream", { message: message([{ text: "hi" }]) })).json();
  assert.equal(body.error.code, -32601);
  assert.equal(body.id, "r_1");
  const bad = await (await fetch(`${mika.origin}/a2a`, { method: "POST", body: "{nope" })).json();
  assert.equal(bad.error.code, -32700);
});

test("with MIKA_TOKEN set, /a2a needs the bearer token", async () => {
  const guarded = await startMika({ replier: speak("ok"), port: 0, token: "s3cret" });
  try {
    const call = (headers: Record<string, string>) =>
      fetch(`${guarded.origin}/a2a`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...headers },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "SendMessage", params: { message: message([{ text: "hi" }]) } }),
      });
    assert.equal((await call({})).status, 401);
    assert.equal((await call({ Authorization: "Bearer wrong" })).status, 401);
    const ok = await call({ Authorization: "Bearer s3cret" });
    assert.equal(ok.status, 200);
    assert.equal((await ok.json()).result.task.status.state, "TASK_STATE_COMPLETED");
    const card = await (await fetch(`${guarded.origin}/.well-known/agent-card.json`)).json();
    assert.deepEqual(card.securitySchemes.bearer.httpAuthSecurityScheme.scheme, "Bearer");
    assert.deepEqual(card.securityRequirements, [{ schemes: { bearer: { list: [] } } }]);
  } finally {
    await guarded.close();
  }
});

test("asks for files: the task ends input-required with a muonFileRequest data part", async () => {
  script = askForTabs;
  seen.length = 0;
  const results = await events(await rpc("SendStreamingMessage", { message: message([{ text: "@Mika can you review the tabs store?" }], {}, { fileRequests: true }) }));
  assert.equal(seen[0].canRequestFiles, true);
  assert.equal(seen[0].resume, null);

  const [first, update, last] = results;
  assert.equal(results.length, 3);
  assert.equal(update.artifactUpdate.artifact.parts[0].text, "Let me look at the tabs store.");
  assert.equal(update.artifactUpdate.lastChunk, true);
  const { status } = last.statusUpdate;
  assert.equal(last.statusUpdate.taskId, first.task.id);
  assert.equal(status.state, "TASK_STATE_INPUT_REQUIRED");
  assert.equal(status.message.role, "ROLE_AGENT");
  const data = status.message.parts.find((p: any) => p.data);
  assert.deepEqual(data, {
    data: { muonFileRequest: { paths: ["src/store/tabs.ts", "src/**/tabs*.test.ts"], reason: "To review the tabs store" } },
    mediaType: "application/json",
  });
  assert.ok(status.message.parts.some((p: any) => typeof p.text === "string" && p.text.includes("src/store/tabs.ts")));
});

test("without fileRequests the replier may not ask, and a stray request still completes", async () => {
  script = async ({ onText }) => {
    onText("Can't see it.");
    return { paths: ["src/a.ts"], reason: "To look", resume: null };
  };
  seen.length = 0;
  const results = await events(await rpc("SendStreamingMessage", { message: message([{ text: "@Mika review this?" }]) }));
  assert.equal(seen[0].canRequestFiles, false);
  assert.equal(results.at(-1).statusUpdate.status.state, "TASK_STATE_COMPLETED");
});

test("a continuation with the same taskId gets the files and completes the same task", async () => {
  script = askForTabs;
  seen.length = 0;
  const asked = await events(await rpc("SendStreamingMessage", { message: message([{ text: "@Mika can you review the tabs store?" }], {}, { fileRequests: true }) }));
  const { id: taskId, contextId } = asked[0].task;
  const artifactId = asked[1].artifactUpdate.artifact.artifactId;

  const notSent = [{ path: ".env", reason: "declined" }];
  const answer = await events(await rpc("SendStreamingMessage", { message: fileAnswer(taskId, contextId, [{ path: "src/store/tabs.ts", text: TABS_SOURCE }], notSent) }));
  const { incoming, resume } = seen[1];
  assert.deepEqual(resume, { round: 1 });
  assert.equal(incoming.taskId, taskId);
  assert.deepEqual(incoming.files, [{ path: "src/store/tabs.ts", mediaType: "text/plain", bytes: Buffer.from(TABS_SOURCE).toString("base64") }]);
  assert.deepEqual(incoming.fileResponse, { summary: "Sent 1 files.", sent: ["src/store/tabs.ts"], notSent });

  assert.equal(answer[0].task.id, taskId);
  assert.equal(answer[0].task.contextId, contextId);
  // The reply continues the same artifact.
  const update = answer[1].artifactUpdate;
  assert.equal(update.artifact.artifactId, artifactId);
  assert.equal(update.append, true);
  assert.equal(update.artifact.parts[0].text, "\n\nThe store looks fine.");
  const last = answer.at(-1).statusUpdate;
  assert.equal(last.taskId, taskId);
  assert.equal(last.status.state, "TASK_STATE_COMPLETED");

  // Memory keeps a note of the shared files, not their contents.
  script = speak("Sure.");
  await events(await rpc("SendStreamingMessage", { message: message([{ text: "thanks" }], { contextId }) }));
  assert.deepEqual(seen[2].history, [
    { role: "user", text: "@Mika can you review the tabs store?\n\n[shared files: src/store/tabs.ts]" },
    { role: "assistant", text: "Let me look at the tabs store.\n\nThe store looks fine." },
  ]);
});

test("file requests stop after three rounds", async () => {
  script = async ({ canRequestFiles, onText }) => {
    if (!canRequestFiles) return void onText("Here's what I can tell.");
    return { paths: ["src/more.ts"], reason: "To see more", resume: null };
  };
  seen.length = 0;
  let results = await events(await rpc("SendStreamingMessage", { message: message([{ text: "@Mika review it" }], {}, { fileRequests: true }) }));
  const { id: taskId, contextId } = results[0].task;
  for (let round = 1; round <= 3; round++) {
    assert.equal(results.at(-1).statusUpdate.status.state, "TASK_STATE_INPUT_REQUIRED");
    results = await events(await rpc("SendStreamingMessage", { message: fileAnswer(taskId, contextId, [{ path: "src/more.ts", text: "x" }]) }));
    assert.equal(results[0].task.id, taskId);
  }
  assert.deepEqual(seen.map((r) => r.canRequestFiles), [true, true, true, false]);
  assert.equal(results.at(-1).statusUpdate.status.state, "TASK_STATE_COMPLETED");
});

test("an answer for an unknown task starts a new task in that context, with the files", async () => {
  script = speak("Read it.");
  seen.length = 0;
  const results = await events(await rpc("SendStreamingMessage", { message: fileAnswer("task-gone", "ctx-kept", [{ path: "src/a.ts", text: "a" }]) }));
  assert.notEqual(results[0].task.id, "task-gone");
  assert.equal(results[0].task.contextId, "ctx-kept");
  assert.equal(seen[0].resume, null);
  assert.equal(seen[0].canRequestFiles, true);
  assert.deepEqual(seen[0].incoming.files.map((f) => f.path), ["src/a.ts"]);
  assert.equal(results.at(-1).statusUpdate.status.state, "TASK_STATE_COMPLETED");
});

test("a task waiting for files can be canceled, and then isn't continued", async () => {
  script = askForTabs;
  seen.length = 0;
  const asked = await events(await rpc("SendStreamingMessage", { message: message([{ text: "@Mika review the tabs store" }], {}, { fileRequests: true }) }));
  const { id: taskId, contextId } = asked[0].task;
  const cancel = await (await rpc("CancelTask", { id: taskId })).json();
  assert.equal(cancel.result.status.state, "TASK_STATE_CANCELED");

  const late = await events(await rpc("SendStreamingMessage", { message: fileAnswer(taskId, contextId, [{ path: "src/store/tabs.ts", text: TABS_SOURCE }]) }));
  assert.notEqual(late[0].task.id, taskId);
  assert.equal(seen[1].resume, null);
});
