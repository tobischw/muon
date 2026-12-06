# External agents

An external agent lives outside Muon, like your company's internal assistant. Mention it in a thread with `@name`, and its reply shows in the thread under its own name. This is early; it works with agents that speak [A2A](https://a2a-protocol.org/) 1.0.

![A thread where the user mentions River, an external agent, and the thread's agent asks River a follow-up](shot:external "Mentioning an external agent, and the thread's agent asking it a follow-up.")

## Adding one

1. Open **Settings → External agents** and click **Add agent…**.
2. Paste its address, like `https://river.example.com`, and click **Find**. Muon reads its Agent Card and shows what it is.
3. Choose the name you'll mention it by, and click **Add @river**.

If it needs a token, paste it in the field Settings shows. It's saved with your keys. The agent itself is saved as `~/.muon/agents/<id>.json`. Extensions can declare external agents too.

## Talking to it

Type `@` in the composer and pick it. The first time you mention it in a thread, Muon asks **Share this thread?**, saying what will be sent: your messages, the replies, and one line per tool step, with no tool output or secrets. Choose **Share and send**.

From then on it's part of the thread: mention it again to keep talking. Its reply appears under its name and icon. To stop, choose **Stop sharing** for it in the thread; a later mention asks again.

## Files

An external agent can ask for files from the project. Muon asks you each time unless you've allowed it in Settings, per project, and secret files are never sent.

## When the agent asks on its own

The thread's agent can ask an external agent itself, when a question is better answered there. Whether it may, ask first, or never do so is set per agent and project. **Settings → External agents → Agent calls per turn** (5 by default) caps how often it asks in one turn before it stops and reports back.

## Turning one off

Each agent has a switch in Settings. Turned off, it isn't offered after `@`, and threads it was in keep their history.

The protocol details are in [external-agents.md](https://github.com/tobischw/muon/blob/main/docs/external-agents.md).
