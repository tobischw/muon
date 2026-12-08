# Scheduled threads and reminders

You can ask for work to start later: after other threads finish, at a time, or both. Muon holds it as a scheduled thread that makes no model calls until it starts. For a plain nudge, it sets a reminder instead. Work that repeats is a recurring schedule, which starts a new thread each time.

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

## Recurring schedules

"Every Monday morning, pull main and check the dependencies" is a recurring schedule. Each time it comes round, it starts a new thread with its prompt, titled like "Weekly dependency check · Mon Dec 7", on a fresh worktree.

Ask for one in words ("every weekday at 8:30, run the test suite and summarize failures"). The agent proposes it as a card, "Repeats: Test summary · Weekdays at 8:30", which you **Confirm** or **Cancel**. Or make one yourself: right-click the project's tab, or press ⌘K, and choose **New recurring schedule…**. Fill in:

- **A name.**
- **Repeat:** **Every day**, **Weekdays**, **Weekly** on the days you pick, **Every few hours**, **Monthly** on a day of the month, or **Custom (cron)** for a 5-field cron expression. Times are in your time zone, and stay there across daylight saving changes.
- **Starts from:** the branch each run builds on. It's the project's main branch unless you name another, like `origin/main`.
- **Fetch first:** run `git fetch` before each run, so it starts from what was last pushed. Only remote branches are updated. Your checkout and its files aren't touched.
- **Folder:** where its threads go in the sidebar.
- **The prompt**, in the usual composer, with `/` skills, model and effort.

Recurring schedules sit in the **Scheduled** group with their next run ("Mon 9:00") and an on/off switch. Click one to see its runs, with their status, and to **Run now**, **Skip next**, **Edit** or **Delete** it. Deleting a schedule leaves the threads it started. Each run's thread opens with a quiet line saying which schedule it came from.

**When Muon was closed or your Mac was asleep** at a run's time, the run starts once when Muon opens or the Mac wakes, if it was due within the last 12 hours. If it was longer ago, it shows as "Missed Mon 9:00" and the schedule waits for the next one. Several missed runs never start several threads. You can change the 12 hours in **Settings → Threads → Catch up on missed recurring runs**.

**On a runner,** a project's recurring schedules live and run on the runner, so they run with your Mac closed. In a shared project, a schedule runs on the account of whoever made it or last changed it, the same as a scheduled thread.

## When a run hits a problem

Scheduled and recurring runs work while you're away, so their agents (and every subagent) can report a problem with the task or their environment: a missing file, a key that's rejected, a tool that fails without saying so. A report doesn't stop the run.

- **In the transcript,** it's a line like "Environment problem: The staging deploy key is rejected", with what the agent saw below it.
- **In the sidebar,** the thread gets a small amber mark, and so does a recurring schedule whose latest run reported one. Its runs list marks each run that did.
- **A notification** says "Nightly deploy · Mon Dec 7 reported a problem", with the summary.

Reports stay with the thread, so past runs keep a record of what went wrong.

## Reminders

"In 10 minutes, remind me to check the deploy" or "tell me when the refactor is done" needs no thread. The agent sets a reminder, which shows in the Scheduled group with a bell. When it's due you get a notification, and no model is called. Hover it to **Cancel**.

> Schedules and reminders run inside Muon, so Muon has to be open, though it can be in the background. A scheduled thread or reminder that came due while it was closed runs when Muon opens, unless it's more than an hour late. Recurring schedules catch up within 12 hours, as above. A project on a runner runs its schedules there.
