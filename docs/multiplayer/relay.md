# Running a relay

A relay lets people reach a computer that can't accept connections, like a laptop at home behind a router. The computer stays connected to the relay while it shares a project; people who join connect to the relay, which passes the traffic along. The relay can't read it: each session is encrypted end to end between the person's Muon and the computer they joined, and their Muon checks that computer's key, so a relay can't pretend to be it either (protocol §3.7, §12.9).

You don't need a relay if everyone is on your Tailscale network. Muon runs no public relay; you run your own.

This is the short version. The step-by-step guide, with Caddy and nginx, systemd units for both setups, certificate renewal and troubleshooting, is the site's **Docs → Multiplayer → Running a relay** (`/docs/multiplayer/relays`, source in [`site/src/docs/pages/multiplayer/relays.md`](../../site/src/docs/pages/multiplayer/relays.md)). Keep the two in step.

## What it needs

- A Linux server with a public address: 1 CPU and 512 MB of memory are plenty. The relay keeps nothing on disk and logs no content, only which host ids register and leave.
- A domain name pointing at it, for a TLS certificate (`relay.example.org` below), and ports 80 and 443 open.
- `muon-relay`, built with Rust and a C compiler:

```sh
cargo build --release -p muon-relay
sudo install -m 755 target/release/muon-relay /usr/local/bin/muon-relay
```

## Run it

People's Muon only connects over `wss://`, so pick one way to serve TLS.

**Behind Caddy** (recommended; it renews certificates on its own). Serve plain WebSocket on loopback and let Caddy forward to it:

```text
# /etc/caddy/Caddyfile
relay.example.org {
    reverse_proxy 127.0.0.1:7392
}
```

```ini
# /etc/systemd/system/muon-relay.service
[Unit]
Description=muon-relay
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=/usr/local/bin/muon-relay --public-url wss://relay.example.org --listen 127.0.0.1:7392 --trust-forwarded
DynamicUser=yes
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
```

**With its own TLS**, using a Let's Encrypt certificate. With a certificate it listens on `0.0.0.0:443`. systemd hands it a copy of the root-only key (`LoadCredential`, systemd 248 or later) and the right to bind port 443:

```sh
sudo certbot certonly --standalone -d relay.example.org
```

```ini
[Service]
LoadCredential=cert.pem:/etc/letsencrypt/live/relay.example.org/fullchain.pem
LoadCredential=key.pem:/etc/letsencrypt/live/relay.example.org/privkey.pem
ExecStart=/usr/local/bin/muon-relay --public-url wss://relay.example.org --tls-cert %d/cert.pem --tls-key %d/key.pem
DynamicUser=yes
AmbientCapabilities=CAP_NET_BIND_SERVICE
Restart=always
RestartSec=2
```

It reads the certificate at startup, so restart it after each renewal with a certbot deploy hook:

```sh
printf '#!/bin/sh\nsystemctl restart muon-relay\n' | sudo tee /etc/letsencrypt/renewal-hooks/deploy/muon-relay.sh > /dev/null
sudo chmod +x /etc/letsencrypt/renewal-hooks/deploy/muon-relay.sh
```

Then, for either setup: `sudo systemctl daemon-reload && sudo systemctl enable --now muon-relay`.

`--public-url` must be the address people use, since hosts sign it. `--trust-forwarded` takes each client's address from the proxy's `X-Forwarded-For`, so the per-address limit applies to people rather than to the proxy; leave it off when nothing sits in front.

A restart drops the connections passing through; hosts register again within 30 seconds (backoff from 0.5 s), and clients reconnect.

## Limits

| Option | Default | What it limits |
|---|---|---|
| `--connections-per-host N` | 32 | Connections to one host at once |
| `--mb-per-minute N` | 256 | Traffic per host, both directions; beyond it, traffic slows down |
| `--idle SECONDS` | 90 | How long a connection may stay silent (Muon pings every 20 s) |
| `--pending-per-ip N` | 8 | Connections from one address waiting for their host |

Fixed: 4,096 sockets at once, 10 s for the TLS and WebSocket handshake, and 10 s for a host to accept an incoming connection. `RUST_LOG=debug` logs more, never content.

## Check it

The relay has no web page. Ask it for a host that isn't connected; a 404 with this text means DNS, TLS, any proxy and the relay all work:

```sh
curl -i --http1.1 https://relay.example.org/c/h_test \
  -H "Connection: Upgrade" -H "Upgrade: websocket" \
  -H "Sec-WebSocket-Version: 13" -H "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=="
# HTTP/1.1 404 Not Found
# That host isn't connected to this relay
```

`journalctl -u muon-relay` shows `relaying for wss://relay.example.org on …` at start, and `h_… registered` once a host shares through it.

## Use it

On the computer that shares, add the relay in **Settings → Multiplayer → Relays**: `wss://relay.example.org`. While it shares a project it stays connected to the relay, the share dialog says "Reachable through Relay (relay.example.org)", and invites created from then on carry `wss://relay.example.org/c/<host id>` beside its other addresses.

For `muon-runner`, add the relay to `multiplayer.relays` in its `settings.json`, or pass `--relay wss://relay.example.org` to `serve`, `invite` and `pair`, which save it there.
