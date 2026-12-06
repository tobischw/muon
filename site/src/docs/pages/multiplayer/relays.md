# Running a relay

A relay lets people reach a Mac that can't accept connections, like a laptop behind a home router. You don't need one if everyone can be on your Tailscale network. Muon runs no public relay, so this guide sets up your own.

## How it works

While your Mac shares a project, it stays connected to the relay, and people who join connect through it. The session inside is encrypted end to end and checked against your Mac's key, so the relay can't read or change the traffic, or pretend to be your Mac. It keeps nothing on disk. See [who can read what](/docs/multiplayer/security#who-can-read-what).

## What you need

A Linux server with a public IP address (1 CPU and 512 MB of memory are plenty), a domain name pointing at it, here `relay.example.org`, and ports 80 and 443 open.

## Build it

On Debian or Ubuntu:

```sh
sudo apt install -y build-essential git curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
git clone https://github.com/tobischw/muon.git && cd muon
cargo build --release -p muon-relay
sudo install -m 755 target/release/muon-relay /usr/local/bin/muon-relay
```

To update, `git pull`, rerun the last two commands, and restart the service.

## Serve it over TLS

Muon only connects to a relay over `wss://`. Pick one option.

### Option A: behind Caddy

Recommended, since Caddy renews the certificate. [Install Caddy](https://caddyserver.com/docs/install#debian-ubuntu-raspbian), set `/etc/caddy/Caddyfile` to the following, and run `sudo systemctl reload caddy`:

```text
relay.example.org {
    reverse_proxy 127.0.0.1:7392
}
```

Then create `/etc/systemd/system/muon-relay.service`:

```ini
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

`--public-url` must be exactly the address people use, since Macs sign it. Use `--trust-forwarded` only behind a proxy. nginx works too, if it passes the `Upgrade`, `Connection` and `X-Forwarded-For` headers, with a `proxy_read_timeout` of 120 seconds.

### Option B: the relay's own TLS

One less program, but the relay restarts on each renewal. Get a certificate, with nothing on port 80:

```sh
sudo apt install -y certbot
sudo certbot certonly --standalone -d relay.example.org
```

Create the service file from Option A with this `[Service]` section instead. It needs systemd 248 or later (Debian 12, Ubuntu 22.04):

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

Have certbot restart the relay after each renewal:

```sh
sudo tee /etc/letsencrypt/renewal-hooks/deploy/muon-relay.sh > /dev/null <<'EOF'
#!/bin/sh
systemctl restart muon-relay
EOF
sudo chmod +x /etc/letsencrypt/renewal-hooks/deploy/muon-relay.sh
```

Macs and people reconnect within 30 seconds of a restart.

## Start and check it

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now muon-relay
journalctl -u muon-relay -f    # relaying for wss://relay.example.org on …
```

From another machine, ask it for a host that isn't there:

```sh
curl -i --http1.1 https://relay.example.org/c/h_test \
  -H "Connection: Upgrade" -H "Upgrade: websocket" \
  -H "Sec-WebSocket-Version: 13" -H "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=="
```

`404 Not Found` with "That host isn't connected to this relay" means it all works.

## Use it

On the Mac that shares, add `wss://relay.example.org` in **Settings → Multiplayer → Relays**, then share. The relay logs `h_… registered`, the Share dialog says "Reachable through Relay (relay.example.org)", and invites from then on carry the relay's address. For a runner, pass `--relay wss://relay.example.org` to `muon-runner up`.

## Flags

| Flag | Default | What it does |
|---|---|---|
| `--public-url URL` | required | The `wss://` address Macs and people use |
| `--listen ADDR` | `0.0.0.0:443` with TLS, else `127.0.0.1:7392` | Where to listen |
| `--tls-cert PEM`, `--tls-key PEM` | none | Serve TLS with this certificate chain and key |
| `--trust-forwarded` | off | Take client addresses from `X-Forwarded-For` |
| `--connections-per-host N` | 32 | Connections to one host at once |
| `--mb-per-minute N` | 256 | Traffic per host. Beyond it, traffic slows down. |
| `--idle SECONDS` | 90 | How long a connection may stay silent. Muon pings every 20 seconds. |
| `--pending-per-ip N` | 8 | Connections from one address waiting for their host |

`RUST_LOG=debug` logs more, never content.

## Troubleshooting

| Problem | Check |
|---|---|
| The Share dialog doesn't mention the relay | The address in Settings matches `--public-url` exactly, and the log shows `registered` while you share. |
| "That host isn't connected to this relay" | Your Mac isn't sharing right now, or Muon is closed. |
| People can't connect, though your Mac registered | Their invite is older than the relay. Send a new one. |
| "Too many connections waiting" | Many people behind one address. Raise `--pending-per-ip`. |

The relay protocol is in [protocol.md §3.7 and §12.9](https://github.com/tobischw/muon/blob/main/docs/multiplayer/protocol.md), and the code in [`crates/muon-relay`](https://github.com/tobischw/muon/tree/main/crates/muon-relay).
