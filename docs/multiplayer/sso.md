# Company sign-in (SSO)

How people at a company get into their team's server with the company's identity provider, without invites, waiting rooms or codes. The protocol it extends is [`protocol.md`](protocol.md) (§2.10 has the wire summary), the screens are in [`ux.md`](ux.md) §4a, team profiles and managed settings in [`teams.md`](teams.md).

## 1. What it's for

1. **IT deploys Muon** with a managed settings file that installs the company's team extension. The extension names the team's server (its address and host key) and the identity provider (its issuer and client id).
2. **An employee opens Muon** and clicks **Sign in with Acme**. Their browser opens the company's sign-in page: Okta, Google Workspace or Microsoft Entra. They're usually signed in there already, so it's one click.
3. **They're in.** The sidebar shows the server's projects: the ones they're in, and the ones the server's rules let them open. Opening one joins it at once. Projects no rule covers show **Ask to join**, which goes to the project's admins as before.

Invites, the waiting room and the verification code stay for everyone outside the company's provider: contractors, family, a second laptop that isn't managed.

## 2. Who decides who someone is

**The host is the relying party.** The team server (a `muon-runner`, or a desktop that hosts) is configured with the identity provider, and it alone decides who a device belongs to:

- It redeems the authorization code at the provider's token endpoint, with its own client id (and client secret, when the app registration has one).
- It verifies the ID token it gets back: the signature against the issuer's published keys (JWKS), `iss`, `aud` (and `azp` when there are several audiences), `exp` and `iat`, and the `nonce`, which binds the token to this session (§3.3).
- It checks the person against its rules: the allowed email domains, the allowed groups, and the rules that map groups and domains to roles in projects (§5).
- It enrolls the device's key, the one proven in the Noise handshake, as that person's device, and writes it to the audit log.

**The client never decides who someone is.** It carries the authorization code from the browser to the host, inside the Noise session, and that's all. Nothing the client says about a person (a name, an email, a group) is read.

## 3. The flow

```text
Ana's Muon                          Acme build server (host)            Okta (issuer)
  │ team profile: server url + host key,
  │ issuer + client id
  │── WebSocket + Noise ─────────────────▶│   host key checked against the
  │◀── welcome { stranger, host.sso } ────│   profile's, before anything else
  │ nonce = HKDF(handshake hash)          │   nonce = HKDF(handshake hash)
  │ PKCE verifier + challenge, state      │
  │ listen on 127.0.0.1:<port>            │
  │── system browser: /authorize?client_id, redirect_uri=http://127.0.0.1:<port>/callback,
  │      scope, state, nonce, code_challenge (S256) ─────────────────────────────▶│
  │                                       │              Ana signs in (or already is)
  │◀── 302 http://127.0.0.1:<port>/callback?code&state ───────────────────────────│
  │ state checked                         │
  │── signIn { code, verifier, redirectUri } ─▶│
  │                                       │── POST /token (code, verifier, redirect_uri,
  │                                       │     client_id [, client_secret]) ──────────▶│
  │                                       │◀── id_token [, refresh_token] ──────────────│
  │                                       │   verify signature (JWKS), iss, aud, azp,
  │                                       │   exp, iat, nonce; domain, groups, rules
  │                                       │   enroll this device's key as Ana
  │◀── result { status: member, member } ─│   audit: ssoSignedIn
  │── listJoinable, subscribe … ─────────▶│
```

### 3.1 The redirect: loopback

The browser returns to `http://127.0.0.1:<port>/callback`, a listener Muon opens on a random port for this one sign-in and closes right after (RFC 8252 §7.3). The `muon://` scheme was the other choice. Loopback wins:

- **Every provider takes it.** Okta, Entra and Google all accept loopback redirects for desktop apps; Google's desktop clients accept only loopback.
- **Nobody else can answer it.** On macOS any app can register `muon://` and receive the code. A loopback port is bound by Muon's own process for the length of the sign-in.
- **It ends in one place.** The listener that started the flow receives its answer and checks its `state`, without routing through the app's link handler, which is for `muon://join` only.

Muon uses the IP literal `127.0.0.1`, not `localhost`, as RFC 8252 §8.3 recommends. A provider that wants a fixed port gets one from the team profile (`redirectPort`).

### 3.2 Why the host redeems the code

The client could redeem the code itself and send the ID token. Muon sends the code instead, and the host redeems it:

- **The relying party talks to the provider.** The ID token arrives at the host straight from the token endpoint over TLS. The host still verifies it in full.
- **Confidential clients work.** A client secret (an Entra or Okta web app, Google's desktop client) lives only on the runner, in its `config.json`, never on employees' Macs.
- **Devices hold no provider tokens.** The device key remains the only credential on a laptop, as it is today. A stolen laptop yields no refresh token for the company's provider.
- **The host can re-check people on its own.** With a refresh token it keeps (§6), it learns that someone was removed from the provider without waiting for their device.

PKCE still matters: the verifier is made on the device and travels to the host only inside the Noise session, so a code caught on the way back from the browser is useless.

### 3.3 The nonce binds the token to the session

Neither side chooses the nonce. Both compute it from the Noise handshake hash, the same input as the verification code (protocol §2.5):

```text
nonce = base64url(HKDF-SHA256(ikm = handshake hash, salt = empty, info = "chamber-sso-nonce", length = 32))
```

So an ID token is good for exactly one session. If a malicious host relayed Ana's sign-in to another server (connecting there as a client and passing Ana's code along), the other server would compute the nonce of *its* session with the relaying host, not the one Ana's browser asked for, and refuse the token. A token captured anywhere else is refused for the same reason. The host refuses a `signIn` whose ID token carries no nonce.

The session has to stay open while the person is in the browser. If it drops, Muon starts the sign-in again; the provider usually remembers them, so it's one more redirect.

### 3.4 When SSO stands in for the verification code

Only when the client knows the host's key in advance. The client offers **Sign in with Acme** only for servers in a team profile, which carries the host key, and it pins that key before connecting (protocol §2.6). Without a pinned key, a code-only join is trusted on first use and the verification code is the only check (§2.6), so sign-in isn't offered there.

The provider's settings come from the same profile, never from the host. A host's `welcome` says which issuer it accepts, and the client compares it with the profile's: if they differ, the client doesn't start a sign-in for that server.

## 4. Configuration

### 4.1 On the server

A runner (or a desktop that hosts) reads the setting `multiplayer.sso`, declared in `preferences.rs` like every setting. On a runner it lives in the runner's own `settings.json` (`~/.muon-runner/settings.json`).

```json
{
  "multiplayer.sso": {
    "issuer": "https://acme.okta.com",
    "clientId": "0oa8f2kq1xYbZ9w3h5d7",
    "domains": ["acme.com"],
    "groups": ["eng", "eng-leads", "design"],
    "rules": [
      { "group": "eng", "projects": ["p_shop", "p_docs"], "role": "collaborator" },
      { "group": "eng-leads", "projects": ["*"], "role": "approver" },
      { "group": "design", "projects": ["p_shop"], "role": "commenter" }
    ]
  }
}
```

| Field | Meaning | Default |
|---|---|---|
| `issuer` | The provider's issuer URL, exactly as its discovery document says it. `https://` (or a loopback address, for tests). | required |
| `clientId` | The app registration's client id. ID tokens must name it in `aud`. | required |
| `domains` | Email domains people must come from: the `hd` claim when the token has one (Google), else the domain of `email` when `email_verified` is true. Leave it out when the issuer is your organization's alone (an Okta org, an Entra tenant). | any |
| `groups` | Groups people must be in, at least one. Leave it out to let anyone the provider vouches for (within `domains`) become a member of the server. | any |
| `groupsClaim` | The ID token claim that lists groups. | `groups` |
| `rules` | What people may open without asking, below. | none |
| `sessionHours` | How long a device's sign-in lasts before the browser again (§6). 1 to 2160. | 168 |
| `recheckMinutes` | How often the server asks the provider whether each signed-in person is still there (§6). 5 to 1440. | 60 |
| `pictures` | Use the picture from a person's account (the ID token's `picture`, which Google and Entra fill in) while they haven't set their own. The server fetches it once, over `https` from a public address only, within 5 seconds and 5 MB, and keeps it only if it's an image (protocol §2.2, §2.10). | `false` |

Each rule:

| Field | Meaning |
|---|---|
| `group`, `domain` or `email` | Who it's for: one of the three. `email` is exact and case-insensitive. |
| `projects` | Shared project ids, or `["*"]` for every shared project. |
| `role` | `viewer`, `commenter`, `collaborator`, `approver` or `admin`. Never `owner`. |

**The client secret**, when the app registration has one, is a secret, so it's never in `settings.json`. `muon-runner sso set-secret` reads it from standard input into the runner's `config.json` (mode 0600). Public clients with PKCE need none.

**`muon-runner sso test`** checks the setting before anyone signs in: it fetches the issuer's discovery document, checks that its `issuer` is the configured one exactly, that it supports the authorization code flow with S256 PKCE, that its JWKS has RS256 or ES256 keys, whether it offers refresh tokens, that each rule's projects are shared, and says which of `domains` and `groups` will be checked. It prints one line per check and the redirect URI to register.

### 4.2 On employees' Macs

The client side is the team profile (teams.md), with an `sso` block next to the servers it applies to:

```json
"teams": [{
  "id": "acme", "name": "Acme",
  "sso": { "issuer": "https://acme.okta.com", "clientId": "0oa8f2kq1xYbZ9w3h5d7", "scopes": ["groups"] },
  "servers": [{ "name": "Acme build server", "url": "wss://muon.acme.dev/chamber", "hostKey": "<base64url Ed25519 key>" }]
}]
```

| Field | Meaning | Default |
|---|---|---|
| `issuer`, `clientId` | As on the server. The button reads "Sign in with" and the team's `name`. | required |
| `scopes` | Scopes beyond `openid email profile`. `offline_access` is added when the provider offers it. | none |
| `params` | Extra authorization request parameters, such as Google's `hd` and `access_type`. The ones the flow sets itself (`client_id`, `redirect_uri`, `response_type`, `scope`, `state`, `nonce`, `code_challenge`, `code_challenge_method`) are refused. | none |
| `redirectPort` | A fixed port for the loopback redirect, for providers that need one registered exactly. 1024 to 65535. | a random free port |

It holds nothing secret. IT installs the team extension with managed settings, as for any team profile:

```json
{
  "settings": { "multiplayer.enabled": true },
  "lock": ["multiplayer.enabled"],
  "extensions": [{ "id": "acme.team", "source": "/Library/Application Support/Muon/acme.team" }]
}
```

The device keeps no provider tokens. After signing in, it's a member of the server with its own key, exactly as after an invite, and `config.json` holds what it held before: its device key.

### 4.3 Okta, Google Workspace and Microsoft Entra

Redirect URI to register everywhere: `http://127.0.0.1/callback` (any port), or `http://127.0.0.1:<redirectPort>/callback` when the profile sets a port.

**Okta.** Create an app integration: OIDC, **Native Application**, grant types Authorization Code and Refresh Token, sign-in redirect URI as above, assigned to the groups that should get in. Add a groups claim to ID tokens (Sign On → OpenID Connect ID Token → Groups claim filter, e.g. "Matches regex `.*`"), or name groups in the filter.
- Server: `issuer` `https://acme.okta.com` (or your custom authorization server, `https://acme.okta.com/oauth2/default`), `clientId` the app's client id, `groups` and `rules` by group name. No `domains` needed: the org issuer is yours alone. No secret for a native app.
- Profile: the same `issuer` and `clientId`, `"scopes": ["groups"]`. If your org matches redirect URIs exactly, port included, set `"redirectPort": 8765` and register `http://127.0.0.1:8765/callback`.

**Google Workspace.** In Google Cloud, create an OAuth client of type **Desktop app**; set the consent screen to Internal so only your Workspace can use it.
- Server: `issuer` `https://accounts.google.com`, `clientId` the client's id, `"domains": ["acme.com"]` (required: Google's issuer is shared by every Google account, so the `hd` claim is what says it's yours), and the client secret with `muon-runner sso set-secret` (Google calls it a secret even for desktop apps). Google's ID tokens carry no groups, so rules use `domain` or `email`.
- Profile: the same `issuer` and `clientId`, `"params": { "hd": "acme.com", "access_type": "offline" }`. `access_type` gets the server a refresh token for its checks. Loopback with any port works.

**Microsoft Entra ID.** Register an application, single tenant, with the **Mobile and desktop applications** platform and the custom redirect URI `http://127.0.0.1/callback`, and allow public client flows. Under Token configuration, add the groups claim (security groups, as group ids, or as `sAMAccountName` for synced groups).
- Server: `issuer` `https://login.microsoftonline.com/<tenant id>/v2.0`, `clientId` the application (client) id, `groups` and `rules` by group object id (or name, with `sAMAccountName`). No `domains` needed: the tenant issuer is yours alone. No secret.
- Profile: the same `issuer` and `clientId`. `offline_access` is added on its own. Entra ignores the port of a loopback redirect.

**GitHub organizations** aren't an OpenID Connect provider for people (GitHub issues no ID tokens to OAuth apps), so they can't use this flow. Section 10 has what it would take.

## 5. Who gets what

**Signing in** makes someone a member of the server itself, like a team invite (protocol §2.9), when the token checks out and they pass `domains` and `groups`. They may then list the projects listed for the team and ask to join them. Someone outside `domains` or `groups` is told "Your Acme account can't use Acme build server." and nothing is enrolled.

**Rules** say which projects people may open without asking, at what role. A person's entitlement in a project is the highest role any of their rules gives there. Rules name shared projects; a rule's project that isn't shared does nothing.

**Opening** a project a rule covers joins it at once (`requestJoin` answers `member` instead of `waiting`), recorded as `memberJoined` by the person, and in the audit log as `ssoJoined` with the rule. Projects no rule covers go through the waiting room, unchanged. `listJoinable` returns the projects listed for the team plus the ones a rule covers, even unlisted, each with `role` when a rule covers it.

**Rules aren't memberships until opened.** A rule for `["*"]` doesn't put forty projects in everyone's sidebar; the projects show as ones they can open.

**When the server checks again** (§6) it reads the person's groups and domain fresh and reconciles: a project they joined by a rule that no longer covers it is left (`memberRemoved`, by the host); a rule that now gives another role changes it (`roleChanged`). If an admin changed their role in that project by hand, the admin's choice stands and the rule no longer touches that project. Someone no longer in `domains` or `groups` is removed from the server altogether (below).

**Who someone is** is the provider's subject (`iss` and `sub`), never the email, which can be reassigned. A second device that signs in as the same person becomes another device of the same member. Their label is the token's `name`, or their email when another member already uses that name. A device already a member as someone else (from an invite) is refused with "This Mac is already signed in to Acme build server as Ana." until it signs out.

## 6. How long it lasts

| What | How long | Then |
|---|---|---|
| A device's sign-in | `sessionHours`, 168 (a week) by default | The device must sign in again: it connects as a stranger (`welcome` says `signInAgain: true`), and Muon shows **Sign in again**. The provider usually remembers the person, so it's one click. Its open sessions end with notice `signInAgain`. |
| A person's standing with the provider | checked every `recheckMinutes` (60) while they're connected, and when they connect if the last check is older | The server refreshes the person's token at the provider and verifies the new ID token like the first (except the nonce, which refreshed tokens don't carry). Their groups are read again and the rules reconciled (§5). |
| The refresh token | The provider's policy | Kept in the server's `config.json`, one per person, replaced whenever the provider rotates it. Without one (the provider didn't issue it), there's no check in between, and `sessionHours` is the only limit: set it short. |

**Deprovisioning.** When the provider refuses the refresh (`invalid_grant`: the person was deactivated, removed from the app, or their sessions were revoked), or the new token fails the domain or group check, the server removes the person from the server: every project, every device, recorded and audited as `ssoDeprovisioned`. Their sessions close at once with 4003, and Muon says "Your Acme account no longer has access to Acme build server." Their past work stays attributed, as for any removed member (protocol §2.7). Signing in again later starts over, under the rules then. Changing the server's `issuer` removes everyone who signed in with the old one, at their next check.

**When the provider can't be reached,** the server keeps people's access until their device's `sessionHours` run out, and tries again at the next check. An outage doesn't lock a team out; a removal still takes effect at the first check that reaches the provider.

**Later: SCIM.** A SCIM 2.0 endpoint on the server would let Okta and Entra push a deactivation the moment it happens, instead of waiting up to `recheckMinutes`. The removal it triggers is the one above.

## 7. Wire

Summarized in protocol §2.10 and the catalogue (§12.6):

- **`welcome`** carries `host.sso: { issuer }` when the host accepts company sign-in.
- **`signIn { id, code, verifier, redirectUri }`**, from a stranger, or from a device whose sign-in lapsed. Answers `result { status: "member", member, email }`. Errors: `unsupported` (this host has no SSO), `invalid` (the code or token didn't check out; deliberately not more specific), `not_admitted` (outside `domains` or `groups`), `already_member` (the device is someone else's), `rate_limited` (counted with redemptions, §10.5).
- **`signOut { id }`**, from a signed-in device: the host forgets this device, answers `{}` and ends the session. Unlike a revoked device, it may sign in again. The person's other devices and memberships stay.
- **`listJoinable`** entries gain `role?`: the role a rule gives, joining at once.
- **`requestJoin { project }`** answers `{ status: "member", member }` when a rule covers the project.
- **Notice `signInAgain`** before the host ends a session whose sign-in lapsed (close 1000). The device reconnects, its `welcome` says `signInAgain: true`, and it keeps trying until the person signs in.
- **Audit entries:** `ssoSignedIn` (member, device, issuer, subject, email), `ssoRefused` (why, without the token), `ssoJoined` (project, role, rule), `ssoRechecked` (changes), `ssoDeprovisioned`, `ssoSignedOut`.

## 8. What people see

In short (ux.md §4a has the screens):

- **A team with sign-in, not yet signed in:** the start page and the Join sheet show one row, "Acme · Sign in with Acme". On a fresh install with a team configured, the first screen after onboarding is that row.
- **Signed in:** the sidebar's **Team** view has a section per team server, under the server's name: the projects you're in, then the projects you can open in muted text. Clicking one joins it, at once when a rule covers it ("Opening shop-app…"), otherwise it reads **Ask to join** and waits for an admin, as before.
- **Settings → Multiplayer** shows "Signed in to Acme build server as ana@acme.com" with **Sign out**.
- **Whose keys pay** doesn't change: it's each project's policy (protocol §9.1). In `members` mode people's turns run on their own provider keys, and Muon asks them to add one when they first message an agent.
- **Codes and links** stay for people outside the company's provider.

## 9. Security review

| Threat | What they could try | Mitigation |
|---|---|---|
| **Token replay** | Present an ID token (or code) captured elsewhere, to this host or another | The nonce is derived from this session's handshake hash, so a token is good for one session only (§3.3). Codes are single-use at the provider and bound to the PKCE verifier, which never leaves the Noise session. `exp` and `iat` are checked with 60 s of leeway. |
| **A host relaying a sign-in to another host** | Get Ana's code or token and use it at a server she didn't mean | Same nonce binding: the second server's session with the relaying host has another handshake hash. |
| **Mix-up between issuers** | Get a token from one provider accepted as another's; a host steering a client to its own provider | The server accepts exactly one issuer and checks `iss` against it, and the discovery document's `issuer` against it (OIDC Discovery §4.3), before trusting its `jwks_uri` or `token_endpoint`. The client takes the issuer and client id from the team profile, never from a host; a host's advertised issuer is only compared. `aud` must contain the server's client id, and `azp` must be it when there are several audiences. |
| **Algorithm confusion** | `alg: none`, an HMAC token signed with a public key | Only RS256 and ES256 are accepted, and only with a key of the matching type from the JWKS. |
| **Key rotation abuse** | Force constant JWKS fetches with unknown `kid`s | An unknown `kid` refetches the JWKS at most once a minute; tokens are refused until a fetch finds the key. |
| **A stolen device** | Use the laptop's device key | As today, revoke it (protocol §2.7). SSO adds a bound: the device's sign-in lapses after `sessionHours`, and the person's removal at the provider removes every device at the next check. Devices hold no provider tokens. |
| **A stolen or leaked runner `config.json`** | Use the refresh tokens | They're refresh tokens for the server's client id, only usable with its secret when it has one. Revoke them at the provider; the provider's own policies (rotation, idle timeouts) apply. The host redacts them from anything sent to members like its other secrets (protocol §4.4). |
| **A malicious host** (a pinned server gone bad, or a desktop host) | Learn people's identity; use their code | It receives the code for its own client id, so it learns who signed in and their groups: that's the point of signing in. It can't use the code or token at another server (nonce), can't get the client to use another provider (profile), and gets no refresh token unless its own client id is offline-capable. Sign-in is offered only for servers in the team profile. |
| **A malicious provider configuration** | A runner owner sets a provider they control, or a too-broad rule | The server's provider is the server owner's choice, like its invites: they could admit anyone anyway. Clients only sign in with the profile's issuer, so a runner can't make employees sign in elsewhere. `sso test` prints who each rule lets in. A rule can't grant `owner`; `admin` is allowed because the owner wrote it. Google's shared issuer requires `domains`, and `sso test` says so. |
| **An open redirect or another app on the loopback** | Catch the code; inject a code into Muon's listener (CSRF) | The listener takes one request on `/callback`, checks `state` (random, 32 bytes) in constant time, and closes. A caught code is useless without the PKCE verifier. |
| **A changed email** | Become someone by taking over their old address | Identity is `iss` + `sub`; email is shown, and only rules with `email` read it, and only when `email_verified` is true. |
| **Confused deputy on the device** | A device already Ana's, signing in as Sam | Refused (`already_member`) until it signs out. |
| **A picture address someone chose** | Point the `picture` claim (editable at some providers) at the server's own network, or at something that isn't an image | Off unless `pictures` is on. Only `https` to public addresses, redirects too; 5 s and 5 MB at most; fetched once per person; decoded and re-encoded, so only an image is kept. |

**Where SSO is trusted, and where it isn't.**
- It replaces the waiting room and the verification code **only** for a server whose key the client pinned from a team profile, and only for the people the server's own rules let in.
- It never raises anyone above what rules say, and never to owner. Admins still change roles by hand; the owner still removes anyone.
- It doesn't change what a role may do, the floor, redaction or budgets (protocol §4, §8.5). A signed-in collaborator is exactly a collaborator.
- A desktop that shares a project with friends doesn't need it and won't offer it; invites stay the way in there.

## 10. Built, and later

Built (see plan.md, "Company sign-in"):

| Path | What |
|---|---|
| `crates/muon-core/src/chamber/sso/` | The server config (`config.rs`), discovery and the JWKS cache (`provider.rs`), ID token verification (`verify.rs`), the token endpoint (`tokens.rs`), rules and reconciling (`rules.rs`), the client's PKCE browser flow (`browser.rs`), and a fake issuer for tests (`fake_issuer.rs`) |
| `crates/muon-core/src/chamber/host/sso.rs` | `signIn`, `signOut`, instant joins, checks and deprovisioning on the host |
| `crates/muon-core/src/engine/e2e/sso.rs` | End to end against the fake issuer |
| `crates/muon-runner` | `muon-runner sso test` and `sso set-secret` |
| `src/features/multiplayer/` | The sign-in row, the team section, signed-in state and sign-out |

Token verification uses [`jsonwebtoken`](https://crates.io/crates/jsonwebtoken) 12.0.0 with its `aws_lc_rs` backend, so it adds no new cryptography: Muon already builds aws-lc-rs for rustls and Chamber. It's the most used JWT crate for Rust, maintained, and does signature checks, algorithm pinning and the registered claims; discovery, the JWKS cache, the nonce and the rules are Muon's, small and tested. `openidconnect` was the alternative: it also does discovery and PKCE, but brings its own HTTP abstraction and the RustCrypto RSA stack beside aws-lc-rs, for parts Muon needs only a few lines of.

Later:
- **SCIM** push deprovisioning (§6).
- **GitHub organizations:** sign in with a GitHub OAuth app, then the server reads the person's org and team memberships with their token (`GET /user/memberships/orgs/{org}`, teams) and maps teams to roles like groups. That's a second kind of provider beside OIDC, with its own checks, and needs the server to keep a GitHub token per person for re-checks.
- **Google groups,** which Google's ID tokens don't carry: the server would read them with the Cloud Identity Groups API under a service account.
- **A team profile inline in `managed.json`,** so IT ships one file instead of the file and the extension.
- **Desktop hosts in a team** advertising themselves, so a colleague's shared Mac shows in the team section too.
