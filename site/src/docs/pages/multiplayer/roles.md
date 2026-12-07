# Roles

Each member has a role in each project. Every role can do what the ones above it can. The host checks the role for every action, whatever the member's Muon shows.

| Role | Adds |
|---|---|
| **Viewer** | See threads, diffs and files. |
| **Commenter** | Suggest a layout to everyone ([Layouts](/docs/workspace/layouts#in-a-shared-project)). Comments, once they're built. |
| **Collaborator** | Message agents, on their own account, and take over paused turns. |
| **Approver** | Allow or deny commands that wait for approval, and merge. Move others' queued messages. |
| **Admin** | Invite people, change roles and remove members. Save **Always allow** rules. Edit the project context and shared memory. Open terminals, on a sandboxed server that allows it. |
| **Owner** | Everything, including **Auto-allow** and terminals. Only the host's owner. |

Admins can give anyone a role up to Approver. Only the owner makes someone an Admin, and nobody can be made Owner.

Viewers receive layout suggestions but can't send them. Nobody's layout changes without their own click.

## Change a role or remove someone

In the **Multiplayer** panel, admins see a role menu, **Disconnect** and **Remove** beside each member below Admin, and the owner beside everyone. Others see the list without the controls. Removing someone stops their turns and withdraws their queued messages; their threads stay. See [Disconnect, remove or stop sharing](/docs/multiplayer/sharing#disconnect-remove-or-stop-sharing).
