# Scheduled threads and reminders

You can ask for work to start later: after other threads finish, at a time, or both. Muon holds it as a scheduled thread that makes no model calls until it starts. For a plain nudge, it sets a reminder instead.

## Asking in words

Tell any thread what you want and when:

- "After the UI refactor finishes, run a linter audit."
- "At 6, update the changelog from today's merged threads."
- "When both migration threads are done, run the full test suite."

The agent finds the threads you mean and proposes the schedule as a card: "Scheduled: Linter audit · starts after 'UI refactor' (running)", with what it will build on. Choose **Confirm**, **Edit** or **Cancel**.

## Scheduling it yourself

In the composer of a new thread, press ⌘-Shift-Return or click the clock (**Schedule…**). In **Schedule a thread**, choose threads it starts after (**All of them** or **Any of them**) and an optional time, then **Schedule**.

## While it waits

Scheduled threads sit in the **Scheduled** group near the top of the sidebar, with a line like "Waiting for UI refactor" or "At 18:00". Open one to see its plan, with **Run now**, **Edit** and **Cancel**.

- **When it starts,** you get a notification ("Linter audit started: UI refactor finished") and it runs like any thread.
- **What it builds on:** the branch of the thread it waited for, when exactly one finished dependency has unmerged work; otherwise your checkout as it is then. Muon never merges branches on its own.
- **When something goes wrong,** it shows **Needs you**: a dependency failed or was stopped, or its time passed more than an hour while Muon was closed. Choose **Run anyway** or **Cancel**. If you fix the dependency instead, it carries on by itself.

## Reminders

"In 10 minutes, remind me to check the deploy" or "tell me when the refactor is done" needs no thread. The agent sets a reminder, which shows in the Scheduled group with a bell. When it's due you get a notification, and no model is called. Hover it to **Cancel**.

> Schedules and reminders run inside Muon, so Muon has to be open, though it can be in the background. One that came due while it was closed runs when Muon opens, unless it's more than an hour late.
