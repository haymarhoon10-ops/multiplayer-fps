# GRIDLOCK

A multiplayer Maze Wars FPS written in Rust using a UDP client-server architecture.

## Run

Start the server (default UDP port `34254`):

```bash
cargo run --release --bin server
```

Optional server flags:
- `--port <PORT>` — UDP port to bind (default `34254`)
- `--level <1|2|3>` — starting level (default `1`)

Start one or more clients (on the same machine or across the network):

```bash
cargo run --release
```

Enter the server IP address (e.g. `127.0.0.1:34254` or the server's LAN IP) and a username to join.

## Controls

| Key | Action |
| --- | --- |
| `W A S D` / Arrow keys | Move |
| Mouse | Look |
| Left click | Shoot (one hit kills) |
| `Tab` | Scoreboard |
| `Esc` | Pause / release mouse |
| `Q` (while paused) | Quit |

## Levels

Three levels of increasing maze difficulty (more dead ends and lower visibility):

1. **TRAINING GROUNDS** — 15x15 open loops, 0 dead ends
2. **THE WARRENS** — 19x19 twisting tunnels, moderate dead ends
3. **BLACKOUT** — 23x23 dense labyrinth, many dead ends

## Structure

- `shared/` — maze layouts, UDP protocol, collision and hitscan physics
- `server/` — authoritative UDP server supporting up to 32 players
- `client/` — 3D Maze Wars client with floating eyeball players, minimap, and FPS display
