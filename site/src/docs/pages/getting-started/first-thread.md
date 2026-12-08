# Your first thread

A thread is one task and the agents working on it. Start one for each thing you want done, and run as many as you like side by side.

## Start it

1. Press ⌘N, or click **New thread** at the top of the Threads panel.
2. Describe the task: "Add a dark mode toggle to the settings page, and keep the choice across reloads."
3. Check the options under the message box: the model, the effort, and the permission mode.
4. Press Return to send.

The line under the box says where it runs: "Runs on its own branch in my-app." Your checkout stays as it is.

## Follow it

- **The transcript** shows what the agent says and does. Runs of similar steps fold into one line, like "Read 4 files", that opens to the calls.
- **Subagents** show as cards in the transcript and nested under the thread in the sidebar. Click one to open its own transcript. See [Subagents](/docs/concepts/subagents).
- **Tasks** above the message box show the agent's plan as it works through it. See [Tasks](/docs/agents/tasks).
- **Processes** the agent starts, like a dev server, show above the message box with their output.
- **The sidebar** shows each thread's status: working, waiting on you, done or failed.

You don't have to wait. Type a message while the agent works and it reads it at its next step. See [The composer](/docs/agents/composer).

## When it needs you

A thread that's waiting moves to **Waiting on you** at the top of the sidebar. It might be asking a question, or asking to run a command. You also get a notification when Muon isn't in front, and a count on its Dock icon. See [Questions and approvals](/docs/agents/questions).

## When it's done

1. Open the **Changes** panel to review what the thread changed, file by file.
2. Click **Merge** to merge the thread's branch into the branch your checkout has checked out: the agent brings your branch in, resolves any conflicts, runs the checks and merges. Or keep talking to the agent to change things.
3. Answer "Done with this thread?" with **Move to Done** once you're finished with it.

Every turn ends with a checkpoint. If you'd like to try another approach, **Fork** from any of them. See [Checkpoints and forks](/docs/concepts/checkpoints).
