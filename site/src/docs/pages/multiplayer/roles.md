# Roles

Each member has a role in each project they're in. Roles build on each other: every role can do what the ones above it can.

| Role | Can | Shown when inviting |
|---|---|---|
| **Viewer** | See threads, diffs and files. | Can see threads, diffs and files. |
| **Commenter** | Everything a Viewer can. Comments aren't built yet, so for now it's the same as Viewer. | Can also comment. |
| **Collaborator** | Message agents, on their own account, and take over paused turns. | Can also message agents, on their own account. Commands run on this Mac. |
| **Approver** | Allow or deny commands that wait for approval, and merge. Move others' queued messages. | Can also allow commands and merge. |
| **Admin** | Invite people, change roles and remove members. Save **Always allow** rules. | Can also invite people and change settings. |
| **Owner** | Everything, including **Auto-allow** and the terminal. The host's owner only. | |

## Rules for changing roles

- Admins can give anyone a role up to Approver. Only the owner can make someone an Admin.
- Nobody can be made Owner.
- Every action is checked against the person's role on the host, every time, whatever their Muon shows.

## Changing someone's role

Open the **Multiplayer** panel (in the activity bar, or project tab menu → **Multiplayer**). Admins see a role menu beside each member, and **Remove**. Others see the same list without the controls.

Removing someone stops agents working on their messages and withdraws their queued messages. Their threads stay. They keep what they've already seen, and see "Tobi removed you."
