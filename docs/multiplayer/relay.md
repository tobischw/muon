# Running a relay

A relay lets people reach a computer that can't accept connections, like a laptop at home behind a router. The computer stays connected to the relay while it shares a project; people who join connect to the relay, which passes the traffic along. The relay can't read it: each session is encrypted end to end between the person's Muon and the computer they joined, and their Muon checks that computer's key, so a relay can't pretend to be it either (protocol §3.7, §12.9).

You don't need a relay if everyone is on your Tailscale network. Muon runs no public relay; you run your own.

## What it needs

- A small server with a public address: 1 CPU and 512 MB of memory are plenty. The relay keeps nothing on disk and logs no content, only which host ids connect and when.
- A domain name pointing at it, for a TLS certificate (`relay.example.org` below).
- `muon-relay`, built with `cargo build --release -p muon-relay` (the binary is `target/release/muon-relay`).

## Run it

**With its own TLS**, using a Let's Encrypt certificate:

```sh
sudo certbot certonly --standalone -d relay.example.org
sudo muon-relay --public-url wss://relay.example.org \
  --tls-cert /etc/letsencrypt/live/relay.example.org/fullchain.pem \
  --tls-key /etc/letsencrypt/live/relay.example.org/privkey.pem
```

It listens on port 443. Restart it after the certificate renews (a certbot deploy hook can do it).

**Behind a reverse proxy** that already handles TLS (Caddy, nginx), serve plain WebSocket on loopback and let the proxy forward to it:

```sh
muon-relay --public-url wss://relay.example.org --listen 127.0.0.1:7392 --trust-forwarded
```

```text
# Caddyfile
relay.example.org {
    reverse_proxy 127.0.0.1:7392
}
```

`--public-url` must be the address people use, since hosts sign it. `--trust-forwarded` takes each client's address from the proxy's `X-Forwarded-For`, so the per-address limit applies to people rather than to the proxy; leave it off when nothing sits in front.

To keep it running, a systemd unit is enough:

```ini
[Unit]
Description=muon-relay
After=network-online.target

[Service]
ExecStart=/usr/local/bin/muon-relay --public-url wss://relay.example.org --listen 127.0.0.1:7392 --trust-forwarded
DynamicUser=yes
Restart=always

[Install]
WantedBy=multi-user.target
```

## Limits

| Option | Default | What it limits |
|---|---|---|
| `--connections-per-host N` | 32 | Connections to one host at once |
| `--mb-per-minute N` | 256 | Traffic per host, both directions; beyond it, traffic slows down |
| `--idle SECONDS` | 90 | How long a connection may stay silent (Muon pings every 20 s) |
| `--pending-per-ip N` | 8 | Connections from one address waiting for their host |

## Use it

On the computer that shares, add the relay in **Settings → Multiplayer → Relays**: `wss://relay.example.org`. While it shares a project it stays connected to the relay, the share dialog says "Reachable through Relay (relay.example.org)", and invites carry `wss://relay.example.org/c/<host id>` beside its other addresses.

For `muon-runner`, add the relay to `multiplayer.relays` in its `settings.json`, or pass `--relay wss://relay.example.org` to `serve`, `invite` and `pair`.
