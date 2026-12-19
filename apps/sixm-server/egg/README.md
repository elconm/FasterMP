# FasterMP on a game panel

A Calagopus and Pterodactyl egg for [sixm-server](../HOSTING.md). It follows the Linux install in [section 10](../HOSTING.md#10-on-linux-without-docker-systemd) and the rented-server notes in [section 9](../HOSTING.md#9-on-linux-in-docker): build the Linux binary from this repository, keep `server.toml`, `admins.txt`, `resources/`, and the server key across restarts, and do not ask a router to open the port.

[Docker Compose](../docker/compose.yml) is unchanged. That setup uses the host's network. A panel container does not.

## Files

| File | Use |
|---|---|
| [egg-sixm-server.yml](egg-sixm-server.yml) | Calagopus. Import this one there. |
| [egg-sixm-server.json](egg-sixm-server.json) | Pterodactyl egg (`PTDL_v2`). Calagopus accepts it without changes. |
| [install.sh](install.sh) | The install script embedded in both eggs. The copies inside the eggs are what the panel runs. |

The two eggs install the same way, start the same command, expose the same variables, and deny the same identity files. The YAML also turns on Calagopus's Separate IP and Port, so the console shows the game address and the port apart. Importing the JSON leaves that display option off.

## Import

**Calagopus:** Admin → Nests → Import → from File. Choose `egg-sixm-server.yml`.

**Pterodactyl:** open a nest, Import Egg, and choose `egg-sixm-server.json`.

## The allocation

The primary allocation is the game port. Players join over **UDP**. The panel publishes that allocation (Calagopus Wings publishes TCP and UDP for every allocation); the game uses the UDP side. `30120` is the usual port when you can choose it.

The process binds `0.0.0.0:SERVER_PORT` inside the container. Docker publishes that UDP port on the allocation, so players still use the allocation's public address. Binding `SERVER_IP` fails with `Cannot assign requested address (os error 99)`: that address belongs to the node, not to the container. The crash line that asks whether the port is in use is the same text for any bind failure. Error 99 is the address. A port already taken is error 98.

## Install and the first start

From build 195 a release also ships a Linux build and a Docker image (`ghcr.io/traidy2222/fastermp-server`). This egg compiles the server itself: install builds Linux `sixm-server` with the Rust in [docker/Dockerfile](../docker/Dockerfile) (`rust:1.98.1-bookworm`, `cargo build --locked --release -p sixm-server`). The runtime image is `ghcr.io/parkervcp/yolks:debian`, which runs that startup command. An empty Git ref builds the latest release, so the server matches the game players have; `main` builds unreleased code. Reinstall runs the build again and replaces the binary: that is how a panel server updates (the console's `restart` also takes a newer release of itself when the release has `sixm-server-linux-x86_64`, which releases from build 195 do).

The compile takes some minutes and needs spare disk (about 3 GB while it runs) and more memory than the running server: give the panel's installer at least 2 GB (Wings `installer_limits`), since the 1 GB default can run out. The build tree is `.sixm-build` in the server directory and is removed when the script finishes. Delete that folder if a killed install left it.

Install then runs `sixm-server init`, which writes `server.toml`, `admins.txt`, and the default resources when they are missing. The first start of the server creates `sixm-server.key` and `sixm-server.cert` beside them. A later start and a reinstall keep all of those.

Startup variables are flags, and a flag wins over `server.toml`. The egg does not rewrite that file. Who can join defaults to `friends` (private, not on the public list; `invite` in the console shows the code). Set it to `everyone` to publish on the list. `home` is only this machine and its LAN. Open port stays `false`: a panel has no router to ask, and the allocation is how UDP gets in.

The console is the panel console.

## Ready and stop

The server is up when the console prints `sixm-server on `, the line from a listen that succeeded (`sixm-server on <address> (UDP/QUIC)`).

Stop is SIGINT. The Pterodactyl egg sends `^C`, which Calagopus maps to SIGINT. That is the clean stop: the server leaves the list first. Give it 15 seconds before a kill, as [section 9](../HOSTING.md#9-on-linux-in-docker) does.

## Do not share the identity

`sixm-server.key` and `sixm-server.cert` are the server's identity. `sixm-server.story.key` is the same kind of secret when a story listing is on. Do not send them to anyone. The egg's file denylist hides those names from the file manager. On Calagopus that list is also left out of panel backups, so a panel backup is not a copy of the identity. Back up the server directory on the node, and keep the key and certificate, as [HOSTING.md](../HOSTING.md) says.

## The public list on a panel

[Section 9](../HOSTING.md#9-on-linux-in-docker) uses host networking so heartbeats come from the machine's own address. A panel container is on the node's Docker network, so the list can record a translated address instead of the allocation. Players can still `connect <allocation ip>:<port>`. On Calagopus, Force Outgoing IP sends traffic out through the allocation IP. Leave it off when that IP is `0.0.0.0`; it needs an address on a real interface. The egg leaves it off.
