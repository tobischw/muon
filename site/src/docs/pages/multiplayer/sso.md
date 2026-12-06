# Sign in with your company

At a company, people don't need invites or codes to reach the team's server. They click **Sign in with Acme**, sign in with the company's account (Okta, Google Workspace or Microsoft Entra), and the server's projects are there.

## What people see

- **Before signing in,** the start page and **Join a project…** show one row per team server: "Acme build server" and **Sign in with Acme**. The browser opens the company's sign-in page; most people are already signed in there, so it comes straight back.
- **After signing in,** the sidebar's **Team** view lists the server's projects: the ones you're in, then the ones you can open, in muted text. **Open** joins at once when the server's rules let you in; otherwise **Ask to join** waits for an admin, as before.
- **Settings → Multiplayer** shows which servers this Mac is signed in to, with **Sign out**.
- After a week (the server decides), Muon asks you to **Sign in again**. If the company removes you, the server's projects leave Muon within the hour.

Whose keys pay doesn't change: it's each project's choice, as in [Whose keys pay](/docs/multiplayer/keys). Invites and codes stay for everyone outside the company.

## How it works

The team server checks who you are, not your Mac. Muon opens the company's sign-in page with a one-time check tied to this connection, the browser brings back a code to Muon, and Muon hands it to the server inside the encrypted session. The server redeems the code with the company's provider, checks the signed answer, and lets this Mac's key in as you. A code or answer caught along the way is useless anywhere else.

Muon offers sign-in only for servers a team extension names, with their key, and only with the provider the extension names. Your Mac keeps no tokens from the provider.

## Setting it up

You need three things: an app registration at your provider, the server's settings, and a team extension with a `sso` block.

**1. At your provider**, register an app for Muon with the redirect URI `http://127.0.0.1/callback`:

| Provider | App type | Notes |
|---|---|---|
| Okta | Native application, Authorization Code and Refresh Token | Add a groups claim to ID tokens. If your org wants an exact port, also set `redirectPort` below. |
| Google Workspace | OAuth client, Desktop app, consent screen Internal | Google's ID tokens carry no groups; rules go by domain or email. |
| Microsoft Entra ID | Single tenant, Mobile and desktop applications, public client flows on | Add the groups claim under Token configuration. |

**2. On the server**, in `~/.muon-runner/settings.json`:

```json
{
  "multiplayer.sso": {
    "issuer": "https://acme.okta.com",
    "clientId": "0oa8f2kq1xYbZ9w3h5d7",
    "groups": ["eng", "eng-leads"],
    "rules": [
      { "group": "eng", "projects": ["p_shop", "p_docs"], "role": "collaborator" },
      { "group": "eng-leads", "projects": ["*"], "role": "approver" }
    ]
  }
}
```

- `issuer` and `clientId` come from your provider: `https://acme.okta.com`, `https://accounts.google.com`, or `https://login.microsoftonline.com/<tenant id>/v2.0`.
- `domains` lists the email domains people must come from. Google needs it (`["acme.com"]`), since every Google account has the same issuer.
- `groups` lists the groups people must be in to sign in at all.
- `rules` say which shared projects people may open without asking, and as what. `"*"` is every shared project. A rule matches a `group`, a `domain` or an `email`.

If the app has a client secret (Google's desktop clients do), keep it out of the settings:

```sh
muon-runner sso set-secret < secret.txt
muon-runner sso test    # checks the provider, and says who gets in and what each rule opens
```

**3. In the team extension**, beside its servers:

```json
"teams": [{
  "id": "acme", "name": "Acme",
  "sso": { "issuer": "https://acme.okta.com", "clientId": "0oa8f2kq1xYbZ9w3h5d7", "scopes": ["groups"] },
  "servers": [{ "name": "Acme build server", "url": "wss://muon.acme.dev/chamber", "hostKey": "<the server's host key>" }]
}]
```

For Google, add `"params": { "hd": "acme.com", "access_type": "offline" }`. Then install the extension on everyone's Mac with [managed settings](/docs/multiplayer/teams).

## How long it lasts

- The server asks the provider about each signed-in person every hour (`recheckMinutes`), and when they connect. Someone the provider no longer vouches for is removed from the server, with every device.
- A Mac's sign-in lasts a week (`sessionHours`), then the person signs in again.
- If the provider can't be reached, people keep their access until their sign-in runs out.

The full design, with the security review, is in [docs/multiplayer/sso.md](https://github.com/tobischw/muon/blob/main/docs/multiplayer/sso.md).
