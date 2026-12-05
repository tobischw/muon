# Mika

Mika is a demo external agent for Muon: a small, real [A2A 1.0](https://a2a-protocol.org/latest/specification/) server, so you can try mentioning an outside agent in a thread (`@Mika …`) without a company agent at hand. It plays a colleague at Muon, a fictional company that sells usage-based billing, and knows the people, teams, projects and internal docs in `org/`. Replies come from Claude, with your own Anthropic key.

The design it implements is `docs/external-agents.md` (§1 for the wire format, §6 for Mika).

## Run it

```sh
pnpm mika
```

This installs Mika's one dependency (`@anthropic-ai/sdk`) on first run and starts the server. It prints one line:

```text
Mika is listening on http://localhost:4747/a2a
```

Needs Node 23.6 or later; the `.ts` files run directly with Node's type stripping.

### Configuration

| Variable | Default | |
|---|---|---|
| `ANTHROPIC_API_KEY` | | The key for Claude. When unset, Mika reads `apiKeys.anthropic` from `~/.muon/config.json`, which is where Muon's settings save it. |
| `MIKA_PORT` | `4747` | The port. Mika listens on `localhost` only. |
| `MIKA_TOKEN` | | When set, `POST /a2a` requires `Authorization: Bearer <token>` and answers 401 otherwise. The card and avatar stay public. |

Mika starts without a key. Each reply then fails with a message saying how to add one, and the key is looked up again on every request, so there's no need to restart after adding it. The key is never logged.

## Try it (30 seconds)

With `pnpm mika` running:

```sh
curl -sN http://localhost:4747/a2a \
  -H 'Content-Type: application/json' -H 'A2A-Version: 1.0' -H 'Accept: text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"SendStreamingMessage","params":{"message":{
        "messageId":"m1","role":"ROLE_USER",
        "parts":[{"text":"Who owns the rating engine, and is she online right now?"}]}}}'
```

You get a stream of events: the task, the reply in chunks, then the final status.

```text
data: {"jsonrpc":"2.0","id":1,"result":{"task":{"id":"task-…","contextId":"ctx-…","status":{"state":"TASK_STATE_WORKING",…}}}}
data: {"jsonrpc":"2.0","id":1,"result":{"artifactUpdate":{"taskId":"task-…","contextId":"ctx-…","artifact":{"artifactId":"artifact-…","parts":[{"text":"Sofia"}]},"append":false,"lastChunk":false}}}
…
data: {"jsonrpc":"2.0","id":1,"result":{"statusUpdate":{"taskId":"task-…","contextId":"ctx-…","status":{"state":"TASK_STATE_COMPLETED","timestamp":"…"}}}}
```

To follow up, send the `contextId` from the first event back in `params.message.contextId`. The card is at `http://localhost:4747/.well-known/agent-card.json`.

### In Muon

Install **Mika** from the mock marketplace (`pnpm mock-marketplace`, then the Extensions tab), or link `tools/mock-marketplace/extensions/muon-samples.mika@1.0.0/` as a dev extension. Then write `@Mika …` in a thread. The extension declares the agent:

```json
"contributes": {
  "externalAgents": [{
    "id": "mika", "name": "Mika", "icon": "mika.png", "protocol": "a2a",
    "url": "http://localhost:4747/a2a",
    "agentCardUrl": "http://localhost:4747/.well-known/agent-card.json",
    "auth": { "type": "none" }, "share": "full"
  }]
}
```

If you run Mika with `MIKA_TOKEN`, use `"auth": { "type": "env", "var": "MIKA_TOKEN" }` and start Muon with the same variable. If you change `MIKA_PORT`, change both URLs.

## What it speaks

The subset of A2A 1.0's JSON-RPC binding that Muon uses (`docs/external-agents.md` §1):

| Endpoint | |
|---|---|
| `GET /.well-known/agent-card.json` | The A2A 1.0 Agent Card: `provider`, `supportedInterfaces` with one `JSONRPC` 1.0 entry, `capabilities` (streaming; no push notifications or extended card), input and output modes, three skills with examples, `iconUrl`, and with `MIKA_TOKEN` a bearer `securitySchemes` entry. Sent with `Cache-Control: max-age=300` and an `ETag` (304 on `If-None-Match`). |
| `GET /avatar.png` | The 64×64 avatar. |
| `POST /a2a` `SendStreamingMessage` | SSE: a `task` (working), `artifactUpdate` chunks (the first with `append: false`, the last with `lastChunk: true`), then a `statusUpdate` (completed, input-required with a file request, failed with a `status.message`, or canceled). |
| `POST /a2a` `SendMessage` | The finished `task`, with its `artifacts`. |
| `POST /a2a` `CancelTask` | Stops the reply in flight, or drops a task waiting for files, and returns the task, canceled. `-32001` for an unknown task, `-32002` for one that already ended. |

Any other method gets `-32601`. Mika accepts 0.3-style parts (`{ "kind": "text", "text": … }`, `"kind": "file"`, `"kind": "data"`) and `"role": "user"` too, but only the 1.0 method names. Hanging up a stream cancels its reply. Request bodies may be up to 16 MB, for files.

**Conversations:** a message without `contextId` starts one, and Mika returns its id. Mika keeps the last 20 turns of each of the 200 most recent conversations in memory, so follow-ups have continuity until it restarts.

**The Muon thread:** when the first part carries `metadata.muon.part: "context"`, it's the shared thread transcript (`[User] …`, `[Agent] …`, `[Agent · tool] …`, `[River] …`). Mika gives it to Claude as the conversation in the Muon thread so far, with the thread's title from `metadata.muon.thread`, and the remaining text parts as what's being asked now (`prompt.ts`).

**Claude:** `claude-opus-5-5` through the official TypeScript SDK, streaming, with adaptive thinking at medium effort. The persona and every file in `org/` form one system prompt, cached across requests. A safety decline is retried on Anthropic's recommended fallback model (`fallbacks: "default"`) before Mika gives up. When the client understands file requests, Claude gets one tool, `request_files`, and decides when to ask.

### Files

Mika reads code from the thread's worktree, and asks Muon for it when a question needs code she hasn't seen ("@Mika can you review the tabs store?"). The convention sits on top of A2A:

- **Files in.** File parts, 1.0 `{ "raw": "<base64>", "filename": "src/app.ts", "mediaType": "text/plain", "metadata": { "muon": { "part": "file", "path": "src/app.ts" } } }` or 0.3 `{ "kind": "file", "file": { "name", "mimeType", "bytes" } }`. Text (`text/plain`, `text/markdown`, `application/json`) goes to Claude as a plain-text document titled with the path, PDFs as base64 documents, and PNG, JPEG, GIF and WebP as images (`files.ts`). Text over 1 MB and other files over 5 MB are left out, and Claude is told so. A text part with `metadata.muon.part: "files"` says what Muon sent and what it didn't; Mika passes it on as information, not as the question.
- **Asking.** Only when the message carries `metadata.muon.fileRequests: true`. Claude calls `request_files` with paths or globs (`*`, `**`, `?`, at most 20) and a reason, and Mika ends the task `TASK_STATE_INPUT_REQUIRED`. The status message has a line of text and a data part `{ "data": { "muonFileRequest": { "paths": […], "reason": "To review the tabs store" } }, "mediaType": "application/json" }`. Whatever Claude said before asking stays in the artifact as the reply so far. Muon also accepts a plain-text line `muon-file-request: src/a.ts, src/**/*.test.ts` in the status message from agents that can't send data parts; Mika uses the data part.
- **The answer.** Muon sends a new message with the same `taskId` and `contextId`: a text part with `metadata.muon.part: "fileResponse"` (a short summary), a data part `{ "muonFileResponse": { "sent": […], "notSent": [{ "path", "reason" }] } }`, then the files, which may be none if the user declined them all. Mika gives Claude the summary and the files as the tool result, and the same task streams on into the same artifact and ends completed. An answer for a task Mika no longer has (it keeps 50 waiting tasks, for an hour) starts a new task in that context, still with the files.
- **Limits.** At most 3 file requests per reply, as in Muon. After the third answer Claude can't ask again and answers with what it has. Conversation memory keeps a note like `[shared files: src/app.ts]`, never the contents.

## Files

| File | What |
|---|---|
| `server.ts` | The HTTP server, JSON-RPC dispatch, tasks and conversation memory. `startMika({ replier, port, token })` takes the reply function, so tests inject a fake. |
| `a2a.ts` | Reading incoming messages (text, file and data parts in both dialects), and the task and status shapes, including the file-request status. |
| `files.ts` | Received files as Claude content blocks, with the size limits. |
| `claude.ts` | The Claude replier, the `request_files` tool and the API key lookup. |
| `prompt.ts` | The persona, the org files as a system prompt, and each request's user turn. |
| `reply.ts` | The `Replier` interface between the server and Claude: it gets the files and whether it may ask for more, and resolves with a file request or nothing. |
| `org/` | The fictional company: `company.md`, `people.md`, `teams.md`, `projects.md`, and `docs/` (architecture, on-call and releases, ADR-012, rituals). Edit freely; Mika reads them at startup. |
| `avatar.ts`, `avatar.png` | The avatar generator (the brand's dither and palette) and its output. Run `node tools/mika/avatar.ts`, then copy the PNG to the sample extension as `mika.png`. |
| `test/server.test.ts` | `node --test tools/mika/test/`: the card, the SSE sequence, context handling, file requests and their continuations, cancel, errors and auth, against a scripted replier. No network. |
| `test/files.test.ts` | Reading file and data parts in both dialects, files as Claude blocks, and `request_files` input. |

## Pointing a real agent at Muon

Mika stands in for an agent your company already runs, like River. Anything that serves A2A works the same way: Google's ADK, the `a2a-sdk` packages and most agent platforms ship servers, and Muon also speaks 0.3 for older ones.

1. Find the agent's A2A endpoint and card, for example `https://river.example.com/a2a` and `https://river.example.com/.well-known/agent-card.json`.
2. Declare it, either in an extension's `contributes.externalAgents` (as above, with an `.svg` or `.png` icon) or for yourself only in `~/.muon/agents/river.json`:

   ```json
   {
     "id": "river",
     "name": "River",
     "icon": "lucide:waves",
     "description": "Our internal agent.",
     "protocol": "a2a",
     "url": "https://river.example.com/a2a",
     "auth": { "type": "env", "var": "RIVER_TOKEN" },
     "share": "sinceLastMention"
   }
   ```

3. Give it credentials: `env` reads a variable, `bearer` uses a token saved in Settings → External agents, and `header` sends a custom header (`docs/external-agents.md` §5).
4. Mention `@River` in a thread. Use `share: "sinceLastMention"` for agents that keep their own history per `contextId`, so Muon sends only what's new.

An agent that wants to tell the thread transcript apart from the question reads `metadata.muon.part` on each part, as `a2a.ts` does here; one that doesn't still gets plain text it can answer.
