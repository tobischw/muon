# muon-runner in a container (docs/remote-runners.md). No image is published; build it yourself:
#
#   docker build -t muon-runner .
#   docker run -d --name muon-runner -p 127.0.0.1:7390:7390 \
#     -v muon-data:/data -v "$PWD/projects:/projects" \
#     -e ANTHROPIC_API_KEY muon-runner
#   docker logs muon-runner          # the owner invite link to paste into Muon
#
# The port is published on loopback only: reach it through an SSH tunnel, Tailscale or a relay.
# /data keeps the runner's keys, members and threads; /projects holds the repositories it works on.

# ---- Build ----------------------------------------------------------------------------------
# The Rust that rust-toolchain.toml pins, on the Debian release the runtime uses.
FROM rust:1.97.1-slim-trixie@sha256:8e8cf8f7fd54a2d23d5a743b3a03f56e26b6c774276c33fa0595111704ebb15c AS build
WORKDIR /src
COPY . .
# The image already has 1.97.1; without this, rust-toolchain.toml would make rustup download
# clippy and rustfmt, which a build doesn't use.
ENV RUSTUP_TOOLCHAIN=1.97.1
RUN cargo build --release --locked -p muon-runner

# ---- Run ------------------------------------------------------------------------------------
FROM debian:trixie-20261104-slim@sha256:a72b4433de1cf7d6bae0c4cee74d0547f58601a643b3375f070c51600d63b6b2
# Agents work in git worktrees; ca-certificates for the model providers' HTTPS.
RUN apt-get update \
  && apt-get install -y --no-install-recommends git ca-certificates \
  && rm -rf /var/lib/apt/lists/*
# Agents run commands as this user, never as root.
RUN useradd --uid 10001 --create-home --shell /bin/sh muon \
  && mkdir -p /data /projects \
  && chown muon:muon /data /projects
COPY --from=build /src/target/release/muon-runner /usr/local/bin/muon-runner
# The extensions bundled with the app (built-in providers among them), where the runner looks:
# <exe dir>/../share/muon-runner/extensions.
COPY --from=build /src/src-tauri/resources/extensions /usr/local/share/muon-runner/extensions
USER muon
VOLUME ["/data", "/projects"]
EXPOSE 7390
ENTRYPOINT ["muon-runner"]
# Inside the container it must listen on all interfaces for the published port to reach it.
CMD ["up", "--yes", "--data", "/data", "--projects", "/projects", "--profile", "muon.runners/ci-box", "--bind", "0.0.0.0:7390"]
