# Reaching your Mac

Muon only connects over links nobody in between can read: `wss://`, or a plain connection to the same machine or to a Tailscale address, which Tailscale encrypts. Your Mac doesn't serve TLS, so a plain address on your Wi-Fi isn't accepted, even in the same room. The Share dialog says which ways work, under **Reachable through**.

## Tailscale

For friends and teams who can join your tailnet. Put both Macs on one tailnet, or share your Mac from Tailscale's admin console. While it shares, your Mac listens on its Tailscale address as well as on **Settings → Multiplayer → Listen on** (`127.0.0.1:7391`), and invites list the Tailscale address first.

## A relay

For people on any network, without a VPN. Your Mac stays connected to the relay while it shares, and people connect through it. The relay can't read the session. Muon runs no public relay: [run your own](/docs/multiplayer/relays), and add it in **Settings → Multiplayer → Relays** before you create the invite.

## An SSH tunnel

For runners and quick tests. Someone with an SSH login on the host forwards its port, and the invite's local address then reaches it:

```sh
ssh -N -L 7391:127.0.0.1:7391 you@host    # a runner's port is 7390
```

## Staying reachable

People reach the project only while your Mac is awake, online and running Muon. Otherwise they see `Tobi's Mac · offline`. For a project people rely on all day, use a [runner](/docs/remote/runners).
