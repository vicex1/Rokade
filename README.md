<div align="center">

# ♟ Chess Engine

**A UCI chess engine written in Rust.**

Search positions, plug it into a UCI-compatible chess GUI, or explore the engine code.

[![Latest release](https://img.shields.io/github/v/release/vicex1/chess-engine?style=for-the-badge&color=7c3aed)](https://github.com/vicex1/chess-engine/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/vicex1/chess-engine/total?style=for-the-badge&color=2563eb)](https://github.com/vicex1/chess-engine/releases)
[![Release date](https://img.shields.io/github/release-date/vicex1/chess-engine?style=for-the-badge&color=0891b2)](https://github.com/vicex1/chess-engine/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/vicex1/chess-engine/engine.yml?branch=main&style=for-the-badge&label=tests)](https://github.com/vicex1/chess-engine/actions/workflows/engine.yml)
[![Rust](https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&logoColor=white&style=for-the-badge)](https://www.rust-lang.org/)

[**⬇ Download latest**](https://github.com/vicex1/chess-engine/releases/latest) ·
[How to use](#quick-start) ·
[Crostini / Chromebook](#chromebook-crostini) ·
[Build from source](#build-from-source)

</div>

---

## What is this?

A standalone chess engine that communicates using the **Universal Chess Interface (UCI)**. It is written in Rust and includes legal move generation, position evaluation, search, multi-thread configuration, and optional Syzygy endgame tablebases.

The engine is under active development. This repository currently contains the engine, not a playable desktop GUI; use it with a chess GUI that supports UCI.

## Highlights

- UCI protocol support for common GUI integrations
- Legal move generation, FEN positions, and repetition tracking
- Search controls for depth, node count, move time, and clocks
- Configurable search threads
- Optional Syzygy tablebases
- Rust test suite, including reference perft positions

## Quick start

Download the latest Linux x86_64 executable from [GitHub Releases](https://github.com/vicex1/chess-engine/releases/latest), make it executable, then register it in a UCI-compatible chess GUI:

```bash
chmod +x chess-engine-linux-x86_64
./chess-engine-linux-x86_64
```

In the GUI's engine settings, add a new **UCI** engine and select the downloaded executable. The engine is a command-line process; it does not draw a chessboard on its own.

To check the UCI handshake and ask for a move from the starting position:

```bash
printf 'uci\nisready\nposition startpos\ngo depth 8\n' \
  | ./chess-engine-linux-x86_64
```

The output includes the engine identity, `uciok`, search information, and a `bestmove`.

## Chromebook (Crostini)

The release binary is for **Linux x86_64**. It works in the Linux development environment on x86_64 Chromebooks.

1. Enable the Linux development environment in ChromeOS **Settings → About ChromeOS → Developers** and open the **Terminal** app.
2. Check the Linux container architecture:

   ```bash
   uname -m
   ```

   Continue with the release download if it prints `x86_64`. For `aarch64` / `arm64`, build from source using the instructions below.

3. Download and run the binary:

   ```bash
   mkdir -p ~/.local/bin
   cd ~/.local/bin
   curl -fL \
     https://github.com/vicex1/chess-engine/releases/latest/download/chess-engine-linux-x86_64 \
     -o chess-engine
   chmod +x chess-engine
   printf 'uci\nisready\nposition startpos\ngo depth 8\n' | ./chess-engine
   ```

4. To play with it, install or open a Linux chess GUI that supports the UCI protocol, add an engine, and select `~/.local/bin/chess-engine` as its executable. Keep the binary in that location so the GUI can find it.

## Build from source

Install Rust (stable) and Cargo, then run:

```bash
git clone https://github.com/vicex1/chess-engine.git
cd chess-engine
cargo test --manifest-path engine/Cargo.toml
cargo build --release --manifest-path engine/Cargo.toml
```

The executable is created at `engine/target/release/chess-engine`.

The project has no standalone GUI yet. See [`CHESS_ENGINE_PROJECT.md`](CHESS_ENGINE_PROJECT.md) for the broader project vision and [`docs/decisions.md`](docs/decisions.md) for development notes.

> **License:** There is no `LICENSE` file yet. Until one is added, don't assume the source is licensed for reuse or redistribution.

## UCI options

| Option | Description |
| --- | --- |
| `Threads` | Search thread setting, from 1 to 64 |
| `SyzygyPath` | Path to local Syzygy tablebase files |

Supported search limits include `depth`, `nodes`, `movetime`, `wtime` / `btime`, increments, and `movestogo`.

## Development

```bash
cargo test --manifest-path engine/Cargo.toml
```

The GitHub Actions workflow runs the engine test suite on pushes and pull requests.

---

<div align="center">
<sub>Built with Rust ♜</sub>
</div>
