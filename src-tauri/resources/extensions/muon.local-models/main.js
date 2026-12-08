// Local models' background page: keeps a log of every model call, so the panel can show what each
// model did. The SDK sits two folders up: muon-ext://localhost/_sdk/.
import { muon } from "../../_sdk/muon.js";
import { emptyLog, recordCall } from "./stats.js";

await muon.ready;
const log = (await muon.storage.get("log")) ?? emptyLog();

// Calls arrive in bursts while a thread works; book each one, and keep storage in step.
muon.agents.onEvent((event) => {
  if (event.type === "modelCall") {
    recordCall(log, {
      at: Date.now(),
      model: event.model,
      durationMs: event.durationMs,
      usage: {
        inputTokens: event.usage.inputTokens,
        outputTokens: event.usage.outputTokens,
        cacheReadTokens: event.usage.cacheReadTokens ?? 0,
      },
      error: event.error ?? null,
    });
    void muon.storage.set("log", log);
  }
});