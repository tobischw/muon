# Processes and the terminal

Agents start dev servers, watchers and test runs as processes that keep running after the command returns. Muon shows each one with its live output. You also have a terminal of your own.

## Agents' processes

- **Above the composer,** a thread's running processes show with their command, how long they've run, and the address a server listens on. Click one to open its output.
- **The Processes panel** lists every process, grouped by thread or by project, with **Stop** for each.
- **A process view** shows the output as a terminal, with **Find** (⌘F) and **Copy output**. You can type into a process's input.
- The thread's tab shows a small count of its running processes.

Ordinary commands an agent runs have a time limit of 120 seconds unless it asks for longer (up to 600). Change it in **Settings → Tools → Command time limit**.

## Your terminal

The **Terminal** panel starts your login shell in the active thread's folder, so you're on its branch. Agents don't see what you do there.

Open it from the "+" menu of a dock group, from ⌘K, or from the empty dock. Exiting the shell closes the tab.
