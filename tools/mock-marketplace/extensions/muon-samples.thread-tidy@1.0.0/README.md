# Thread tidy

A sample of organizing threads from an extension (docs/extensions-design.md §18, "Extension API step 1").

- **File in folder…** in a thread's menu (or ⌘K) offers the folders from its setting, in Muon's own picker, and files the thread there. A folder that doesn't exist yet is made.
- **Add ticket number…** asks for a number like `LIN-42` and puts it in front of the thread's name.
- **Move idle threads to Done…** in a folder's menu (or ⌘K) lists the threads that haven't worked for a few days and, once you confirm, moves them to Done. The toast that follows has **Undo**.
- Threads that sat idle that long get a quiet mark on their row.

It sees thread titles and status (`agents:read`) and organizes them (`threads:organize`: renames, folders and Done). It can't delete anything, read conversations, or switch an agent's mode.
