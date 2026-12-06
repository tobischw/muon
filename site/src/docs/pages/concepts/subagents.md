# Subagents

An agent can hand parts of its work to subagents, which run in parallel, each with its own transcript, status and cost. You can follow each one.

## How they start

The thread's agent starts a subagent with its `task` tool, giving it a description and a brief. Several in one reply run at the same time. Subagents can start their own, up to three levels deep.

You don't have to ask for them. Agents use subagents when a job splits cleanly, like reviewing three modules or trying two fixes. You can ask too: "Use subagents to update each of the four API clients."

## Following them

- **In the transcript,** each subagent is a card with its status and a summary of what it's doing. Click **Open** to see its own transcript.
- **In the sidebar,** subagents are nested under their thread, with their status and current activity. Hover one for its card, as with a thread: time, cost, tokens and tool calls, and which model smart models chose for it.
- **Colors.** Each agent gets one of eight colors, shown as small dots: in the transcript margin, in the process list and on panel tabs. It's how you tell whose output is whose.

When a subagent finishes, its report goes back to the agent that started it, which carries on.

## Talking to a subagent

A subagent's message box says "You can message it once it finishes". After that, a message continues it, and its parent sees what you send. A continued subagent shows "Resumed" on its card.

## Which model they use

With smart models on (the default), each subagent gets a model sized to its job: a smaller, cheaper one for searching and reading, a mid-size one for ordinary implementation. It never gets a bigger or more expensive model than its thread's. The model shows on its card when it differs from the thread's. See [Smart models and profiles](/docs/models/smart-models).

**Scouts** are a special kind of subagent: a quick, read-only search on a small model, titled "Scout: …", that tells the asking agent which lines to read.
