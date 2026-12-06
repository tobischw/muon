# Running a relay

A relay lets people reach a Mac that can't accept connections, like a laptop at home behind a router. This guide sets one up on a small Linux server, from building `muon-relay` to checking that it works.

## How a relay works

While your Mac shares a project, it keeps a connection open to the relay. Someone who joins connects to the relay instead of to your Mac, and the relay joins the two connections byte for byte.

```text
your Mac ── /h ─────────▶ relay   registers, proving it holds the Mac's key
Ana ─────── /c/h_7q2m… ─▶ relay   "incoming connection" ─▶ your Mac
your Mac ── /a/c_91 ────▶ relay   joins the two connections
```

The session inside is encrypted end to end between Ana's Muon and your Mac, and her Muon checks your Mac's key. So the relay can't read the traffic, change it, or pretend to be your Mac. [What a relay can see](#what-a-relay-can-and-cant-see) has the details.

You don't need a relay if everyone can be on your Tailscale network. Muon runs no public relay; you run your own.

## What you need

- **A Linux server with a public IP address.** 1 CPU and 512 MB of memory are plenty. The relay keeps nothing on disk.
- **A domain name** pointing at it, for a TLS certificate. This guide uses `relay.example.org`.
- **Ports 80 and 443** open to the internet. 443 is for the relay; 80 is for getting and renewing certificates.
- **Rust and a C compiler** to build `muon-relay`, on the server or on another Linux machine of the same architecture.

## Build muon-relay

On Debian or Ubuntu:

```sh
sudo apt install -y build-essential git curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"

git clone https://github.com/tobischw/muon.git
cd muon
cargo build --release -p muon-relay
sudo install -m 755 target/release/muon-relay /usr/local/bin/muon-relay
```

The repository pins its Rust version, which rustup installs on the first build. Check the binary runs:

```sh
muon-relay --help
```

It prints its options. There's no config file; everything is a flag.

## Choose how to serve TLS

People's Muon only connects to a relay over `wss://`, so the relay needs a TLS certificate. Either:

- **Put it behind Caddy** (recommended). Caddy gets and renews the certificate on its own, and the relay listens only on the server's loopback address.
- **Let it serve TLS itself** with a Let's Encrypt certificate from certbot. One less program, but you restart the relay when the certificate renews.

Pick one and follow its section.

## Option A: behind Caddy

### 1. Install Caddy

Install it from Caddy's package repository, following [Caddy's install guide](https://caddyserver.com/docs/install#debian-ubuntu-raspbian). It runs as a service from the start.

### 2. Point it at the relay

Replace `/etc/caddy/Caddyfile` with:

```text
relay.example.org {
    reverse_proxy 127.0.0.1:7392
}
```

and reload it:

```sh
sudo systemctl reload caddy
```

Caddy passes WebSocket connections through as they are, and adds the client's address in `X-Forwarded-For`.

### 3. Run the relay as a service

Create `/etc/systemd/system/muon-relay.service`:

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

Then start it, and have it start at boot:

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now muon-relay
```

- `--public-url` must be the exact address people use, since Macs sign it when they register. It's also the address you'll add in Muon.
- `--trust-forwarded` takes each client's address from `X-Forwarded-For`, so the per-address limit applies to people rather than to Caddy. Use it only when a proxy sits in front, since anyone could set that header otherwise.
- `DynamicUser=yes` runs the relay as a throwaway user with no access to the rest of the system. It needs nothing more.

Using nginx instead? Forward the upgrade headers, the client's address, and allow a long read timeout:

```text
location / {
    proxy_pass http://127.0.0.1:7392;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_read_timeout 120s;
}
```

## Option B: the relay's own TLS

### 1. Get a certificate

With nothing listening on port 80:

```sh
sudo apt install -y certbot
sudo certbot certonly --standalone -d relay.example.org
```

The certificate lands in `/etc/letsencrypt/live/relay.example.org/`. certbot also installs a timer that renews it.

### 2. Try it in the foreground

```sh
sudo muon-relay --public-url wss://relay.example.org \
  --tls-cert /etc/letsencrypt/live/relay.example.org/fullchain.pem \
  --tls-key /etc/letsencrypt/live/relay.example.org/privkey.pem
```

With a certificate, it listens on `0.0.0.0:443`. It logs `relaying for wss://relay.example.org on 0.0.0.0:443 with TLS`. Stop it with Ctrl-C.

### 3. Run it as a service

The private key is readable only by root, so let systemd hand the relay a copy rather than running it as root. Create `/etc/systemd/system/muon-relay.service`:

```ini
[Unit]
Description=muon-relay
After=network-online.target
Wants=network-online.target

[Service]
LoadCredential=cert.pem:/etc/letsencrypt/live/relay.example.org/fullchain.pem
LoadCredential=key.pem:/etc/letsencrypt/live/relay.example.org/privkey.pem
ExecStart=/usr/local/bin/muon-relay --public-url wss://relay.example.org --tls-cert %d/cert.pem --tls-key %d/key.pem
DynamicUser=yes
AmbientCapabilities=CAP_NET_BIND_SERVICE
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
```

`%d` is the folder systemd puts the credentials in, and `CAP_NET_BIND_SERVICE` lets the relay use port 443 without root. This needs systemd 248 or later: Debian 12, Ubuntu 22.04 and newer have it.

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now muon-relay
```

### 4. Restart it when the certificate renews

The relay reads its certificate at startup. Have certbot restart it after each renewal:

```sh
sudo tee /etc/letsencrypt/renewal-hooks/deploy/muon-relay.sh > /dev/null <<'EOF'
#!/bin/sh
systemctl restart muon-relay
EOF
sudo chmod +x /etc/letsencrypt/renewal-hooks/deploy/muon-relay.sh
sudo certbot renew --dry-run
```

A restart drops the connections passing through at that moment. Macs register again within 30 seconds, and people's Muon reconnects on its own.

## Check that it works

**1. Its log.** It should say where it's listening:

```sh
journalctl -u muon-relay -f
```

```text
INFO muon_relay: relaying for wss://relay.example.org on 127.0.0.1:7392
```

**2. From another machine.** The relay has no web page; it only answers WebSocket requests. Ask it for a host that isn't there:

```sh
curl -i --http1.1 https://relay.example.org/c/h_test \
  -H "Connection: Upgrade" -H "Upgrade: websocket" \
  -H "Sec-WebSocket-Version: 13" -H "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=="
```

```text
HTTP/1.1 404 Not Found

That host isn't connected to this relay
```

That answer means DNS, TLS, the proxy if there is one, and the relay all work. A certificate error means TLS isn't set up yet; a connection error means the port is closed or nothing listens on it.

**3. From Muon.** Add the relay (next section) and share a project. The relay's log shows `h_… registered`, and the Share dialog shows "Reachable through Relay (relay.example.org)".

## Add it in Muon

On the Mac that shares:

1. Open **Settings → Multiplayer → Relays** and add `wss://relay.example.org`.
2. Share a project. While it shares, your Mac stays connected to the relay.
3. Create the invite after adding the relay: invites carry `wss://relay.example.org/c/<host id>` beside the Mac's other addresses. Invites made before don't.

People who join need nothing extra: the address is in their invite.

For a runner, add the relay to `multiplayer.relays` in its `settings.json`, or pass it to `serve`, `invite` and `pair`, which save it there:

```sh
muon-runner serve --relay wss://relay.example.org
```

## Limits and flags

| Flag | Default | What it does |
|---|---|---|
| `--public-url URL` | required | The address Macs and people reach the relay at. `wss://` |
| `--listen ADDR` | `0.0.0.0:443` with TLS, else `127.0.0.1:7392` | Where to listen |
| `--tls-cert PEM`, `--tls-key PEM` | none | Serve TLS with this certificate chain and key. Both or neither. |
| `--trust-forwarded` | off | Take client addresses from `X-Forwarded-For`. Only behind a proxy. |
| `--connections-per-host N` | 32 | Connections to one host at once |
| `--mb-per-minute N` | 256 | Traffic per host, both directions. Beyond it, traffic slows down rather than drops. |
| `--idle SECONDS` | 90 | How long a connection may stay silent. Muon pings every 20 seconds. |
| `--pending-per-ip N` | 8 | Connections from one address waiting for their host. Raise it if many people join from one office network. |

Some limits are fixed: 4,096 open sockets at once, 10 seconds to finish the TLS and WebSocket handshake, and 10 seconds for a host to accept an incoming connection.

`RUST_LOG=debug` in the service's environment logs more, such as connections that fail. Even then, it logs no content.

## Updating

```sh
cd muon && git pull
cargo build --release -p muon-relay
sudo install -m 755 target/release/muon-relay /usr/local/bin/muon-relay
sudo systemctl restart muon-relay
```

## Troubleshooting

| Problem | Check |
|---|---|
| The Share dialog doesn't mention the relay | The address in Settings starts with `wss://` and matches `--public-url` exactly. The relay's log shows `registered` while you share. |
| People get "That host isn't connected to this relay" | Your Mac isn't sharing right now, or Muon is closed. |
| People can't connect but your Mac registered | Their invite predates the relay. Send a new one. |
| "Too many connections waiting" | Many people behind one address. Raise `--pending-per-ip`. |
| Everyone shows the proxy's address in the log | Add `--trust-forwarded`. |

## What a relay can and can't see

| A relay sees | A relay can't |
|---|---|
| Host ids, which are random | Read messages, transcripts, files or presence |
| IP addresses of Macs and people | Tell who a person is, or which project they joined |
| When connections open and close | Change, reorder or replay anything |
| How much traffic passes | Pretend to be your Mac, or a member |

The worst a relay can do is drop or delay traffic. It keeps nothing on disk, and logs only which hosts register and leave.

The relay protocol is in [protocol.md §3.7 and §12.9](https://github.com/tobischw/muon/blob/main/docs/multiplayer/protocol.md), and the code is in [`crates/muon-relay`](https://github.com/tobischw/muon/tree/main/crates/muon-relay).
