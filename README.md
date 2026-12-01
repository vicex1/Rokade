<div align="center">

# ♟ Chess Engine

**A UCI chess engine written in Rust.**

Search positions, plug it into a UCI-compatible chess GUI, or explore the engine code.

[![Latest release](https://img.shields.io/github/v/release/vicex1/chess-engine?style=for-the-badge&color=7c3aed)](https://github.com/vicex1/chess-engine/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/vicex1/chess-engine/total?style=for-the-badge&color=2563eb)](https://github.com/vicex1/chess-engine/releases)
[![Release date](https://img.shields.io/github/release-date/vicex1/chess-engine?style=for-the-badge&color=0891b2)](https://github.com/vicex1/chess-engine/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/vicex1/chess-engine/engine.yml?branch=main&style=for-the-badge&label=tests)](https://github.com/vicex1/chess-engine/actions/workflows/engine.yml)
[![Rust](https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&logoColor=white&style=for-the-badge)](https://www.rust-lang.org/)

[**⬇ Releases**](https://github.com/vicex1/chess-engine/releases) ·
[Use in En Croissant](#use-in-en-croissant) ·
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

Download the prebuilt binary for your platform from [Releases](https://github.com/vicex1/chess-engine/releases):

- **Windows x64:** download the `.exe` and select it in a UCI-compatible chess GUI.
- **Apple Silicon Mac:** download and extract the `.tar.gz`; select the `chess-engine` file in the extracted folder.

These are UCI engines, not standalone chessboard apps; use them with a UCI-compatible GUI such as En Croissant. Intel Macs and Linux users can build from source.

### Use in En Croissant

1. Download the Windows `.exe`, or download and extract the macOS ARM64 `.tar.gz`, from [Releases](https://github.com/vicex1/chess-engine/releases). You can also build from source.
2. Open En Croissant and go to **Engines**. Choose **Add Engine**, select the **Local** tab, then browse to the downloaded `.exe`, the extracted macOS `chess-engine`, or `engine/target/release/chess-engine`.
3. En Croissant reads the engine name from its UCI handshake. Confirm the name and select **Add**.
4. Open an analysis board, select the newly added engine, and start analysis.

The engine runs as a background command-line process; it does not draw a board itself. En Croissant supports UCI engines and handles the board and analysis interface.

To check the UCI handshake directly from a terminal:

```bash
printf 'uci\nisready\nposition startpos\ngo depth 8\n' \
  | engine/target/release/chess-engine
```

You should see `uciok`, search information, and a `bestmove`.

## Build from source

Install Rust (stable) and Cargo, then run:

```bash
git clone https://github.com/vicex1/chess-engine.git
cd chess-engine
cargo test --manifest-path engine/Cargo.toml
cargo build --release --manifest-path engine/Cargo.toml
```

The executable is created at `engine/target/release/chess-engine` (Windows: `engine/target/release/chess-engine.exe`).

The project has no standalone GUI yet. See [`CHESS_ENGINE_PROJECT.md`](CHESS_ENGINE_PROJECT.md) for the broader project vision and [`docs/decisions.md`](docs/decisions.md) for development notes.

This project is distributed under the [GNU General Public License, version 3 or later](LICENSE).

## UCI options

| Option | Description |
| --- | --- |
| `Threads` | Search thread setting, from 1 to 64 |
| `SyzygyPath` | Path to local Syzygy tablebase files |
| `AspirationWindow` | Aspiration window, from 25 to 300 |
| `NullMoveBaseReduction` | Null-move base reduction, from 1 to 3 |
| `ReverseFutilityMargin` | Reverse-futility margin, from 40 to 160 |
| `LmrDeepReduction` | Late-move reduction, from 1 to 3 |
| `RazoringMargin` | Razoring margin, from 100 to 400 |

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
