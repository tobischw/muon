# Questions and approvals

Agents stop and ask when they need a decision from you. Every such request puts the thread under **Waiting on you** at the top of the sidebar until you answer.

![A thread waiting on a multiple-choice question and a request to run a command](shot:interactive "A question and a command waiting for an answer, with the test loop running beside them.")

## Questions

When an agent asks with its `ask_user` tool, you get a card titled **A question for you**, or "3 questions for you". Each question has two to six choices, sometimes one marked **Recommended**, plus **Other…** for an answer in your own words.

- Press 1–9 to pick, ← and → to move between questions, and ⌘-Return to submit.
- **Skip** tells the agent you'd rather not answer, and it carries on without.

Agents also ask in plain text sometimes. Reply in the composer as usual.

## Requests to run something

In Auto-edit and Ask, an agent that wants to run a command or edit a file shows a request: **Allow once**, **Always allow** a rule for the project, **Auto-allow** the rest of the thread, or **Deny**. See [Permission modes](/docs/concepts/permissions).

## Proposals

Some actions are proposed as cards for you to confirm, whatever the permission mode:

- A [scheduled thread](/docs/agents/scheduling) the agent wants to set up: **Confirm**, **Edit** or **Cancel**.
- An [MCP server](/docs/extensions/mcp) it wants to add: **Add**, **Edit** or **Cancel**.
- Sending files to an [external agent](/docs/remote/external-agents).

## Getting your attention

- A notification when Muon isn't in front: "Fix flaky test needs you" or "has a question". Turn these off in **Settings → Notifications → System notifications**.
- A count on Muon's Dock icon of threads waiting on you (**Dock badge**).
- Right-click Muon in the Dock for **Waiting on you**, **Running** and **Recent projects**.
