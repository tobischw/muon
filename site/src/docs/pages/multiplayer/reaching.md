# Reaching your Mac

To join a project shared from your Mac, other people's Muon has to reach it over the network, securely. There are three ways, and the Share dialog says which ones work under **Reachable through**.

| Way | Good for | Setup |
|---|---|---|
| [Tailscale](#tailscale) | Friends and teams who can join your tailnet | Install Tailscale on both Macs |
| [A relay](#a-relay) | People on any network, without a VPN | Run `muon-relay` on a small server |
| [An SSH tunnel](#an-ssh-tunnel) | Runners and quick tests | An SSH login on the host |

## Why not just the local network

Muon only connects over encrypted transport the network can't read: `wss://`, or plain connections to the same machine or a Tailscale address, which Tailscale encrypts. Your Mac's own listener doesn't serve TLS, so a plain address on your Wi-Fi isn't accepted, even in the same room. Use Tailscale there too.

## Tailscale

1. Install [Tailscale](https://tailscale.com) on your Mac and on each other person's Mac, and put them on the same tailnet, or share your Mac with them from Tailscale's admin console.
2. Share the project. **Reachable through** shows "Tailscale (100.x.y.z)".

While it shares a project, your Mac listens on its Tailscale address as well as the one in **Settings → Multiplayer → Listen on** (`127.0.0.1:7391` by default). Invites list the Tailscale address first.

## A relay

A relay is a small server you run with a public address. Your Mac stays connected to it while it shares a project, and people who join connect to the relay, which passes the traffic along. It can't read it: the session is encrypted end to end between their Muon and your Mac.

Muon runs no public relay. [Running a relay](/docs/multiplayer/relays) walks through setting one up; then add it in **Settings → Multiplayer → Relays**.

## An SSH tunnel

If the other person can log in to the host over SSH, they can forward its port to their own Mac, and the invite's local address then reaches the host:

```sh
ssh -N -L 7391:127.0.0.1:7391 you@host
```

For a runner, forward its port, `7390`, the same way.

## Keeping your Mac available

People can only reach the project while your Mac is awake, online and running Muon. When it isn't, members see `Tobi's Mac · offline` and can read what they had on screen, but not send. For a project people rely on all day, host it on a [remote runner](/docs/remote/runners) instead: a computer that stays on. `muon-runner up` sets one up with the same three ways in, and asks which.
