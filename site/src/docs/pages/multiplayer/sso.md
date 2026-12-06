# Company sign-in

People reach a team's server with their company account (Okta, Google Workspace or Microsoft Entra) instead of invites and codes. [A company](/docs/multiplayer/company) walks through the setup; this page has the details.

## How it works

Muon offers **Sign in with Acme** only for servers a team extension names, with their key, and only with the provider it names. The browser brings a one-time code back to Muon, which hands it to the server inside the encrypted session. The server redeems it with the provider, checks the answer against its rules, and lets this Mac in as that person. A code caught along the way is useless anywhere else, and Macs keep no provider tokens.

Signing in makes someone a member of the server. Rules say which projects they open at once; for the rest, they **Ask to join**.

## On the server

`multiplayer.sso` in the runner's `~/.muon-runner/settings.json`:

| Field | Meaning | Default |
|---|---|---|
| `issuer` | The provider's issuer URL, exactly as its discovery document gives it | required |
| `clientId` | The app's client id | required |
| `domains` | Email domains people must come from. Required for Google. | any |
| `groups` | Groups people must be in, at least one | any |
| `groupsClaim` | The ID token claim that lists groups | `groups` |
| `rules` | What people open without asking | none |
| `sessionHours` | How long a Mac's sign-in lasts, 1 to 2160 | 168 |
| `recheckMinutes` | How often the server checks each person with the provider, 5 to 1440 | 60 |

A rule names who it's for (`group`, `domain` or `email`), its `projects` (shared project ids, or `["*"]`) and a `role` up to `admin`. People get the highest role their rules give.

`muon-runner sso set-secret` reads a client secret from standard input, so it stays out of `settings.json`. `muon-runner sso test` checks the provider and says who each rule lets in.

## In the team extension

A team's `sso` block takes `issuer` and `clientId` as on the server, and optionally `scopes` beyond `openid email profile` (like `groups` for Okta), `params` for the sign-in page (like Google's `hd`), and `redirectPort`, for providers that need an exact redirect port registered.

## How long it lasts

- A Mac's sign-in lasts `sessionHours`, then Muon asks to **Sign in again**.
- The server checks each person with the provider every `recheckMinutes`, and when they connect. Someone the provider no longer vouches for is removed from the server, with every device.
- If the provider can't be reached, people keep access until their sign-in runs out.
- **Sign out** in **Settings → Multiplayer** makes the server forget this Mac. Changing the server's `issuer` removes everyone who signed in with the old one.

The full design and its security review are in [docs/multiplayer/sso.md](https://github.com/tobischw/muon/blob/main/docs/multiplayer/sso.md).
