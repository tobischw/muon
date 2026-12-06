# Processes and the terminal

Agents start dev servers, watchers and test runs as processes that keep running after the command returns. Muon shows each one with its live output. You also have terminals of your own, which show alongside them.

## Agents' processes

- **Above the composer,** a thread's running processes show with their command, how long they've run, and the address a server listens on. Click one to open its output.
- **A process view** shows the output as a terminal, with **Find** (⌘F) and **Copy output**. You can type into a process's input.
- The thread's tab shows a small count of its running processes.
- **In the sidebar,** a thread whose agent has stopped but whose processes still run shows a small terminal mark, also in Done. Hover it for the ports, like "A process on :5173 is still running".

Ordinary commands an agent runs have a time limit of 120 seconds unless it asks for longer (up to 600). Change it in **Settings → Tools → Command time limit**.

## The Processes panel

The **Processes** panel lists the processes of the thread in front, or of the whole project with the **Thread / Project** switch.

- **Running processes come first.** Finished ones fold into a **Finished** group, which shows how each one ended. It opens by itself while you search or filter for finished ones.
- **Search** by command, agent or thread title, or port (`:3000`).
- **The filter menu** at the end of the search field narrows by status (**All**, **Running**, **Finished**, **Failed**) and, with several agents, by agent.
- **Stop** ends a running process. ↑ and ↓ move between rows.

## Your terminals

**New terminal** starts your login shell in the thread's folder, so you're on its branch. Open one from:

- the terminal button in the Processes panel's header,
- ⌘K → **New terminal**, or ⌃\` (also from inside a terminal),
- the thread's menu → **New terminal**.

Your terminals show in the Processes panel and above the composer with the thread's processes, as "Your terminal" or the program running in them, like `vim`. They count as running only while a program runs, so an idle shell doesn't mark a thread as still running. Exiting the shell closes the tab.

## Sharing a terminal with the agent

Your terminals are private: agents don't see them, or what you do in them. To let the thread's agent in, turn on **Share with agent** in the terminal's header. Then:

- The agent hears it was shared at its next step, and can read the terminal's output.
- It can type a line into it, but **only with your approval, every time**, even in Auto-allow. You can't always allow it.
- It can never stop your terminal.

The transcript notes each change, like "You shared Terminal 2". Turn the switch off and the terminal is private again.
