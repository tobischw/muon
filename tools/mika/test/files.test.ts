// The pure pieces of file sharing: reading file and data parts in both A2A dialects, turning
// files into Claude content blocks, and validating Claude's file requests. No network.
// Run: node --test tools/mika/test/
import assert from "node:assert/strict";
import { test } from "node:test";
import { fileRequestStatus, readMessage, type Incoming, type SharedFile } from "../a2a.ts";
import { readFileRequest } from "../claude.ts";
import { fileBlocks, MAX_BINARY_BYTES, MAX_TEXT_BYTES, sharedNote } from "../files.ts";
import { turnText } from "../prompt.ts";

const b64 = (text: string) => Buffer.from(text).toString("base64");

test("reads 1.0 file parts, the files note, fileRequests and taskId", () => {
  const parsed = readMessage({
    message: {
      taskId: "task-7",
      contextId: "ctx-7",
      parts: [
        { text: "Sent src/app.ts. Not sent: .env (secret).", metadata: { muon: { part: "files" } } },
        { text: "@Mika review this" },
        { raw: b64("let a = 1;"), filename: "app.ts", mediaType: "text/plain", metadata: { muon: { part: "file", path: "src/app.ts" } } },
        { raw: b64("PNG"), filename: "docs/logo.png", mediaType: "image/png" },
        { url: "https://example.com/x.pdf", mediaType: "application/pdf" },
      ],
      metadata: { muon: { fileRequests: true } },
    },
  }) as Incoming;
  assert.equal(parsed.taskId, "task-7");
  assert.equal(parsed.ask, "@Mika review this");
  assert.equal(parsed.filesNote, "Sent src/app.ts. Not sent: .env (secret).");
  assert.equal(parsed.fileRequests, true);
  assert.equal(parsed.fileResponse, null);
  assert.deepEqual(parsed.files, [
    { path: "src/app.ts", mediaType: "text/plain", bytes: b64("let a = 1;") },
    { path: "docs/logo.png", mediaType: "image/png", bytes: b64("PNG") },
  ]);
});

test("reads a 0.3 file-request answer: fileResponse text, data part and file parts", () => {
  const parsed = readMessage({
    message: {
      role: "user",
      taskId: "task-8",
      parts: [
        { kind: "text", text: "Sent 1 of 2 files. Not sent: .env (the user declined).", metadata: { muon: { part: "fileResponse" } } },
        { kind: "data", data: { muonFileResponse: { sent: ["src/app.ts"], notSent: [{ path: ".env", reason: "declined" }] } } },
        { kind: "file", file: { name: "src/app.ts", mimeType: "text/plain", bytes: b64("x") } },
      ],
    },
  }) as Incoming;
  assert.equal(parsed.taskId, "task-8");
  assert.equal(parsed.ask, "");
  assert.equal(parsed.fileRequests, false);
  assert.deepEqual(parsed.fileResponse, {
    summary: "Sent 1 of 2 files. Not sent: .env (the user declined).",
    sent: ["src/app.ts"],
    notSent: [{ path: ".env", reason: "declined" }],
  });
  assert.deepEqual(parsed.files, [{ path: "src/app.ts", mediaType: "text/plain", bytes: b64("x") }]);
});

test("an answer with every file declined still counts as something to answer", () => {
  const parsed = readMessage({
    message: { taskId: "t", parts: [{ data: { muonFileResponse: { sent: [], notSent: [{ path: "a.ts", reason: "declined" }] } }, mediaType: "application/json" }] },
  }) as Incoming;
  assert.deepEqual(parsed.files, []);
  assert.deepEqual(parsed.fileResponse, { summary: null, sent: [], notSent: [{ path: "a.ts", reason: "declined" }] });
});

test("the file request status carries the data part", () => {
  const status = fileRequestStatus({ paths: ["src/app.ts"], reason: "To review it" });
  assert.equal(status.state, "TASK_STATE_INPUT_REQUIRED");
  assert.deepEqual(status.message?.parts[1], { data: { muonFileRequest: { paths: ["src/app.ts"], reason: "To review it" } }, mediaType: "application/json" });
});

test("files become documents and images, and oversized or unknown files become a note", () => {
  const files: SharedFile[] = [
    { path: "src/app.ts", mediaType: "text/plain", bytes: b64("const x = 1;") },
    { path: "README.md", mediaType: "text/markdown", bytes: b64("# Hi") },
    { path: "spec.pdf", mediaType: "application/pdf", bytes: b64("%PDF") },
    { path: "shot.png", mediaType: "image/png", bytes: b64("PNG") },
    { path: "big.json", mediaType: "application/json", bytes: Buffer.alloc(MAX_TEXT_BYTES + 1).toString("base64") },
    { path: "huge.png", mediaType: "image/png", bytes: Buffer.alloc(MAX_BINARY_BYTES + 1).toString("base64") },
    { path: "app.wasm", mediaType: "application/wasm", bytes: b64("\0asm") },
  ];
  assert.deepEqual(fileBlocks(files), [
    { type: "document", title: "src/app.ts", source: { type: "text", media_type: "text/plain", data: "const x = 1;" } },
    { type: "document", title: "README.md", source: { type: "text", media_type: "text/plain", data: "# Hi" } },
    { type: "document", title: "spec.pdf", source: { type: "base64", media_type: "application/pdf", data: b64("%PDF") } },
    { type: "text", text: "shot.png" },
    { type: "image", source: { type: "base64", media_type: "image/png", data: b64("PNG") } },
    { type: "text", text: "big.json was not passed on: it's over Mika's 1 MB limit." },
    { type: "text", text: "huge.png was not passed on: it's over Mika's 5 MB limit." },
    { type: "text", text: "app.wasm was not passed on: Mika can't read application/wasm files." },
  ]);
  assert.equal(sharedNote(["a.ts", "b.ts"]), "[shared files: a.ts, b.ts]");
  assert.equal(sharedNote([]), "");
});

test("request_files input is validated", () => {
  assert.deepEqual(readFileRequest({ paths: [" src/a.ts ", ""], reason: "To check" }), { paths: ["src/a.ts"], reason: "To check" });
  assert.equal(typeof readFileRequest({ paths: [] }), "string");
  assert.equal(typeof readFileRequest({ paths: Array.from({ length: 21 }, (_, i) => `f${i}.ts`) }), "string");
  assert.equal(typeof readFileRequest(null), "string");
});

test("the turn text shows Muon's files note, and stands in for a lost question", () => {
  const base = readMessage({ message: { parts: [{ text: "Sent src/app.ts.", metadata: { muon: { part: "files" } } }, { text: "review?" }] } }) as Incoming;
  assert.match(turnText(base), /<shared_files>\nSent src\/app.ts.\n<\/shared_files>\n\nWhat's being asked of you now:\n<request>\nreview\?\n<\/request>$/);

  const orphan = readMessage({ message: { parts: [{ text: "Sent 1 of 1 files.", metadata: { muon: { part: "fileResponse" } } }] } }) as Incoming;
  assert.match(turnText(orphan), /you asked Muon for files\. Sent 1 of 1 files\.\nContinue with what you were asked/);
});
