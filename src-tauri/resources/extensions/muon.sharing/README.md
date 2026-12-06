# Sharing presets

Ways to share a project in one pick. **Share…** lists them first; picking one fills in the whole dialog, and **Adjust** shows the fields if you want to change any of them.

| Preset | Role | Turns use | Invite | Commands |
|---|---|---|---|---|
| Pair with someone | Collaborator | Their own keys | 1 day, 1 person | Wait for your approval |
| Small team | Collaborator | Their own keys | 7 days, up to 10 people | As set in Settings |
| Review only | Commenter | | 7 days, up to 10 people | |
| Demo or class | Collaborator | This Mac's keys, $2 a day each | 1 hour, up to 30 people | Edits and commands wait for your approval |

Everyone still waits for you to let them in, whichever preset you pick. "Turns use" and the command rule apply when a project is shared for the first time; a project that's already shared keeps its own.

## Add your own

Any extension can contribute `sharingPresets`. A preset can only hold what the dialog itself offers: a role up to Admin, an expiry of 1 hour, 1 day, 7 days or 30 days, 1 to 100 uses, `ask` or `autoEdit` for commands, and a daily budget only for turns on this Mac's keys.

```json
"sharingPresets": [{
  "id": "pair", "title": "Pair with someone", "description": "One person, on their own keys. Commands wait for you.",
  "role": "collaborator", "turns": "members", "inviteExpires": "1d", "uses": 1, "floor": "autoEdit"
}]
```

An organization's team extension can also list presets to show first; see `docs/multiplayer/teams.md`.

Turn this extension off in Extensions to hide these presets; the dialog's fields stay.
