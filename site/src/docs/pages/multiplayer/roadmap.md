# Roadmap

Multiplayer is built in milestones. This is where each part stands. "In progress" means part of it is built but you can't use it fully yet.

## M1: invites, roles and turns on your own account

The foundation: a host, people joining it, and turns that run on each person's own keys.

| Item | Status |
|---|---|
| Invites as links and codes, with a waiting room and a six-digit code to compare | Shipped |
| Roles, checked on the host for every command and tool call | Shipped |
| Authorship: who wrote every message, and whose Muon ran every turn | Shipped |
| Turns on each person's own account, with tools on the host | Shipped |
| The host's keys with a daily budget per person, the default on runners | Shipped |
| Paused turns: resume, or continue on your own account | Shipped |
| Leaving, and removing people | Shipped |
| Sharing from `muon-runner` | Shipped |

## M2: presence, approvals and reaching home machines

| Item | Status |
|---|---|
| Presence: who's here, what they're viewing, who's typing | Shipped |
| `muon-relay`, for reaching Macs behind a router | Shipped |
| The approvals experience: names of approvers, "Allowed by Sam", approvals in Waiting on you | In progress |
| The owner paying for particular people's turns, with a budget each | In progress |
| Activity: the project's audit log in the People panel | In progress |
| Usage: what each person spent, in the People panel | Planned |
| Mentioning people, and questions addressed to one person | Planned |
| Comments on transcript items, diff lines and files | Planned |
| Git fetch for members: a thread's branch in your own repository | Planned |
| An extension API for who's here | Planned |
| Shared projects on by default | Planned |

The approvals rules already hold on the host: only approvers can allow, and not for their own turns. What's missing is the interface around them. The audit log and per-person paying also work in the engine, without a way to see or set them in the app yet.

## Runners

A runner is a host that stays on, set up from the command line and added in Muon like any other computer.

| Item | Status |
|---|---|
| `muon-runner up`: a guided setup the first time, remembered after, and `--yes` for CI, Docker and services | Shipped |
| Runner profiles: Personal server, Team server and CI box, and `contributes.runnerProfiles` for more | Shipped |
| Add a runner in Muon: paste the link `up` prints, or pick a team's server | Shipped |
| Prebuilt `muon-runner` for macOS and Linux, with an install script that checks it | In progress: built by the release workflow from the next release |
| A `Dockerfile` for the runner | Shipped; no image is published yet |
| Moving a project from your Mac to a runner, or running one thread there | Planned. Older runners paired with a token can do the second today |

## M3: live editing, if needed

| Item | Status |
|---|---|
| Editing files yourself in a shared project, one person at a time, with a three-way compare when an agent changed the file meanwhile | Planned |
| Typing in the same file at once, only if people turn out to need it | Planned |

## M4: hosted servers

| Item | Status |
|---|---|
| Hosted servers that run shared projects in a sandbox, with accounts and billing | Planned |
| Lending your provider key to a host, as Chamber 0.2 | Planned |

The detailed plan is [plan.md §4](https://github.com/tobischw/muon/blob/main/docs/multiplayer/plan.md#4-milestones).
