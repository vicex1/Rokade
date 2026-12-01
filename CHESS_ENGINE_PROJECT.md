# Project: A Chess Engine That Challenges Stockfish (+ Chess.com-Style GUI)

> **How to use this file:** Keep it in the root of your repo as `PROJECT.md`. Paste it (or the relevant phase) at the start of every DeepSeek session so the AI always has the full context, goals and rules. Work one small task at a time and never accept code that has not passed its tests.

---

## 1. Vision and Goals

### 1.1 What we are building

Two products in one repository:

1. **The Engine**: a UCI chess engine written from scratch, aiming to reach the top tier of engines and eventually beat the latest Stockfish.
2. **The GUI**: a desktop app where you can
   - play chess normally (against the engine, with clocks, adjustable strength), and
   - import PGN files and get **Chess.com-style game review**: eval bar, evaluation graph, best-move arrows, move classifications (Brilliant, Great, Best, Mistake, Blunder...), accuracy scores and a summary report.

### 1.2 Honest expectations

Stockfish is the product of more than a decade of work by hundreds of contributors, with a distributed testing framework (Fishtest) that has played billions of games, and neural networks trained on enormous datasets. Beating it is a **research-level, multi-year, compute-hungry** goal. This plan is built so that:

- You get a **working, strong engine and a finished GUI early** (months, not years).
- Every improvement is **measured**, so you always know whether you are getting closer.
- The final phase focuses on finding a **real differentiator**, because copying Stockfish's recipe only gets you near it.

### 1.3 Definition of "better than Stockfish"

An engine is "better" only if it **wins a statistically significant match** against the latest Stockfish release:

- same hardware, same time control, same opening book,
- tested at **1 thread** and at **multiple threads**,
- result confirmed with **SPRT** (Sequential Probability Ratio Test) or at least 10,000+ games with Elo error bars.

Anything less ("it beat Stockfish in 3 games") is noise.

### 1.4 Success milestones

| Milestone | Meaning | How to verify |
|---|---|---|
| M1 | Legal, bug-free move generation | Perft matches reference numbers |
| M2 | Plays full games over UCI | Runs in cutechess/fastchess without crashing or illegal moves |
| M3 | Beats a casual human / ~2000 Elo | Match vs weak engines |
| M4 | Strong classical engine (~3000+ Elo) | Gauntlet vs known engines |
| M5 | Neural evaluation (NNUE) working | SPRT: NNUE version beats classical version |
| M6 | Top-tier engine | Gauntlet vs top open-source engines |
| M7 | Competitive with Stockfish | SPRT vs Stockfish, Elo difference within error bars |
| M8 | Better than Stockfish | SPRT proves positive Elo difference |

---

## 2. Technology Decisions

### 2.1 Engine language

| Option | Pros | Cons |
|---|---|---|
| **Rust** (recommended for a fresh start) | Memory safe, fast, great tooling, easy multithreading | Slightly steeper for beginners |
| **C++** | Industry standard for engines, best if you want to read Stockfish | Easier to introduce memory bugs |

> **License warning:** Stockfish is GPLv3. If you copy or derive code from it, your engine must also be GPLv3 and open source. Writing from scratch (studying ideas, not copying code) keeps you free to choose your own license. Ideas and algorithms are not copyrightable; code is.

### 2.2 Neural network training

- **PyTorch** for training, or a dedicated trainer such as **bullet** (Rust) or **nnue-pytorch** (Stockfish's trainer).
- Training needs a **GPU**. Cloud GPUs are fine to start.

### 2.3 GUI stack (recommended)

- **Tauri** (small, fast desktop shell; Electron also works)
- **React + TypeScript**
- **chessground** (the board component Lichess uses)
- **chess.js** (rules, FEN, PGN parsing for the GUI side)
- The engine runs as a **separate UCI process** (a "sidecar"). The GUI talks to it over stdin/stdout.
- Until your engine is ready, use **Stockfish** (native binary or WASM) as a placeholder so the GUI can be built and tested.

### 2.4 Testing tools

- **fastchess** or **cutechess-cli**: run automated engine-vs-engine matches
- **OpenBench** (self-hosted): distributed SPRT testing for engine changes
- **UHO-style or other balanced opening books**: so games are not decided by the opening alone
- **Syzygy tablebases**: perfect endgame play for up to 6-7 pieces

---

## 3. Repository Layout

```
chess-project/
├── PROJECT.md                  # this file
├── engine/
│   ├── Cargo.toml
│   ├── src/
│   │   ├── main.rs             # entry point, UCI loop
│   │   ├── uci.rs              # UCI protocol parsing/output
│   │   ├── board/              # bitboards, position, FEN, zobrist
│   │   ├── movegen/            # magic bitboards, legal move generation
│   │   ├── search/             # alpha-beta, TT, ordering, pruning
│   │   ├── eval/               # classical eval, then NNUE inference
│   │   ├── time.rs             # time management
│   │   └── tb.rs               # Syzygy probing
│   └── tests/                  # perft, tactics suites, unit tests
├── training/
│   ├── datagen/                # self-play data generation
│   ├── trainer/                # PyTorch / bullet configs
│   └── nets/                   # trained networks (versioned)
├── testing/
│   ├── books/                  # opening books
│   ├── scripts/                # match runners, SPRT helpers
│   └── results/                # logged test results
├── gui/
│   ├── src-tauri/              # Tauri backend (spawns the engine)
│   └── src/                    # React front end
└── docs/
    └── decisions.md            # log of design decisions and test results
```

---

## 4. Engine Roadmap

Each phase lists **what to build**, **why**, and **acceptance criteria** (the tests that must pass before moving on).

### Phase 0: Setup (Weeks 1-2)

**Build**
- Git repo, the layout above, CI that runs `cargo test` on every commit.
- Install fastchess/cutechess-cli, download a balanced opening book and a few reference engines (including the latest Stockfish) for later testing.
- Write `docs/decisions.md` and log every experiment from day one.

**Why:** Chess engine development is mostly *measurement*. Setting up testing first prevents months of unmeasurable "improvements."

**Done when:** a script can launch two UCI engines and play a 100-game match automatically.

---

### Phase 1: Board Representation and Move Generation (Weeks 2-6)

**Build**
- **Bitboards**: one 64-bit integer per piece type and color.
- **Position struct**: FEN parsing/printing, side to move, castling rights, en passant, halfmove clock, fullmove number.
- **Zobrist hashing**: a 64-bit key per position, updated incrementally.
- **Attack generation** using **magic bitboards** for sliders (bishop, rook, queen).
- **Legal move generation**, including castling, en passant, promotions, pins and checks.
- **Make/unmake move** (fast, reversible).

**Why:** Everything else depends on this. A single move generation bug will corrupt every later result.

**Acceptance: perft.** Perft counts the leaf nodes of the full move tree to a given depth. These are well-known reference values:

| Position | FEN | Depth | Nodes |
|---|---|---|---|
| Start position | `rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1` | 1 | 20 |
| | | 2 | 400 |
| | | 3 | 8,902 |
| | | 4 | 197,281 |
| | | 5 | 4,865,609 |
| | | 6 | 119,060,324 |
| "Kiwipete" | `r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1` | 1 | 48 |
| | | 2 | 2,039 |
| | | 3 | 97,862 |
| | | 4 | 4,085,603 |
| | | 5 | 193,690,690 |
| Position 3 | `8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1` | 1 | 14 |
| | | 2 | 191 |
| | | 3 | 2,812 |
| | | 4 | 43,238 |
| | | 5 | 674,624 |

> Also test more positions from the Chess Programming Wiki's perft results page. **Do not proceed until every number matches exactly.** (Double-check these numbers against that page; never trust any AI, including me, blindly on exact values.)

---

### Phase 2: UCI Protocol and a Playable Baseline (Weeks 5-8)

**Build**
- The **UCI protocol**: `uci`, `isready`, `ucinewgame`, `position`, `go` (with `wtime`, `btime`, `winc`, `binc`, `movetime`, `depth`, `nodes`, `infinite`), `stop`, `setoption`, `quit`.
- Output `info depth ... score cp ... nodes ... nps ... pv ...` lines (the GUI's analysis features depend on this).
- A simple evaluation: material + piece-square tables.
- A basic alpha-beta search.

**Acceptance:** the engine plays complete games against another engine in fastchess with **zero illegal moves, crashes or time losses** over 1,000 games.

---

### Phase 3: Strong Search (Months 2-4)

Add features **one at a time**. After each, run an SPRT test. Keep it only if it passes.

| Feature | What it does |
|---|---|
| Iterative deepening | Search depth 1, 2, 3... so you always have a best move and good ordering |
| Principal Variation Search (PVS) | Searches the expected best move fully, others with a narrow window |
| Aspiration windows | Narrow search window around the previous score |
| Quiescence search | Resolves captures at leaf nodes to avoid the horizon effect |
| Transposition table | Caches results by Zobrist key; huge speedup |
| Move ordering | TT move, good captures (MVV-LVA / SEE), killer moves, history heuristics, counter-moves |
| Null-move pruning | Skips a turn to prove a position is already good enough |
| Late Move Reductions (LMR) | Searches unlikely moves to lower depth |
| Futility / razoring / reverse futility | Prunes hopeless nodes near the leaves |
| Check extensions, singular extensions | Searches critical lines deeper |
| Lazy SMP | Simple, effective multithreading |
| Syzygy tablebases | Perfect endgame knowledge |
| Time management | Spend time wisely based on stability and score swings |
| Repetition detection | Recognizes threefold repetition from game and search history |

**Tuning:** once the basics are in, tune search constants with **SPSA** (an automated parameter tuner), run through your testing framework.

**Acceptance:** each feature has an SPRT result logged in `docs/decisions.md`. The engine should reach roughly **3000+ Elo** on common rating lists/gauntlets before moving on.

Local test tooling lives in `testing/scripts/`: `run_match.py` runs paired-color Fastchess matches with node or time limits, optional logistic-model SPRT, and randomized supplied openings; `run_spsa.py` tunes bounded UCI search parameters through paired-color matches. They save experiment logs and metadata but do not replace the need for a suitable opening suite, a baseline build, and recorded strength-validation results.

---

### Phase 4: Neural Evaluation, NNUE (Months 3-6)

NNUE ("Efficiently Updatable Neural Network") is a small neural network designed to run fast on CPUs. It is the standard for top engines.

**Concept**
- Input: a sparse set of features describing the position (commonly piece-square features relative to each king's position, e.g. "HalfKA"-style).
- Hidden layer: the "accumulator", a large vector that is **updated incrementally** when a move is made, instead of recomputed from scratch.
- A few small dense layers produce a score.
- Weights are **quantized** (int8/int16) and computed with **SIMD** instructions (AVX2, AVX-512, NEON).

**Pipeline**

1. **Data generation:** have your engine play itself (or use public datasets) and record `(position, search score, game result)`.
2. **Training:** train the network in PyTorch/bullet to predict a blend of the search score and the game result.
3. **Export and quantize** the net into a file your engine loads.
4. **Inference in the engine:** implement incremental accumulator updates and SIMD dense layers.
5. **Test:** SPRT new net vs old eval/net.
6. **Iterate:** use the stronger engine to generate better data, retrain, repeat.

**Acceptance:** the NNUE engine beats the classical-eval engine by a large margin (expect several hundred Elo on the first working version).

> Be prepared for **many** iteration cycles. The improvement comes from the loop: better data -> better net -> better data.

---

### Phase 5: Reaching the Top Tier (Months 6-12)

- Bigger and better-designed networks (more inputs, king buckets, output buckets, extra feature sets such as threats or pawn structure).
- More and higher-quality training data (deeper searches, more diverse positions, endgames).
- Continued search tuning and new heuristics; study published engine ideas on the Chess Programming Wiki and the open-source engines' repositories.
- Set up distributed testing (OpenBench) if you can get volunteer or rented machines.

**Acceptance:** M6/M7. Gauntlets against top open-source engines show your engine in the same neighbourhood.

---

### Phase 6: The Differentiator (Month 12+)

Matching Stockfish's recipe will not beat it. Choose **one idea at a time** and test it rigorously. Candidates:

| Idea | Rationale |
|---|---|
| **Policy network** for move ordering/pruning | Stockfish's search relies on hand-crafted heuristics; a learned policy could prune better |
| **Distillation from a large teacher network** | Train a huge slow network (transformer-style) offline, distill into a fast NNUE student |
| **Learned search decisions** (LMR/pruning amounts predicted by a model) | Replace tuned formulas with learned ones |
| **Much better training data** | Quality and diversity of data matters as much as architecture |
| **Endgame specialization** | Dedicated nets or knowledge for specific material configurations |
| **Better time management** | Easy Elo in real tournament conditions |

Your background in building a mathematical reasoning LLM may be useful here, especially for the policy-network and distillation ideas, since both are about learning decision-making from search results.

**Rule:** every idea needs an SPRT result. Ideas that lose Elo get deleted, no matter how elegant.

---

## 5. GUI Roadmap

Build in parallel with the engine. The GUI only needs the UCI protocol, so it works with Stockfish until your engine is ready.

### 5.1 Play mode (MVP: weeks 3-8)

- Interactive board: drag-and-drop and click-to-move, legal move highlights, last-move highlight, promotion dialog.
- Play vs engine: choose color, time control, and strength (via `UCI_LimitStrength` and `UCI_Elo`, or `Skill Level`).
- Clocks with increment, move list, takeback, resign/draw, flip board.
- Premoves, sounds, themes and piece sets.
- Save and load games as PGN; load positions from FEN.

### 5.2 Analysis mode: Chess.com-style game review (weeks 6-16)

**Import:** open a `.pgn` file or paste PGN text; support multi-game PGN files with a game list.

**Per-move analysis pipeline**
1. Walk through every position in the game.
2. For each position, run the engine to a fixed depth or time (e.g. depth 18-22, or 1-2 seconds per move). Use **MultiPV 2-3** so you also know the second-best move.
3. Store: best move, evaluation (centipawns or mate), principal variation.
4. Compare the evaluation **before** the move with the evaluation **after the move the player actually played**.

**UI components**
- **Eval bar** beside the board.
- **Evaluation graph** across the whole game; click a point to jump there.
- **Best-move arrow** and optional engine lines with depth.
- **Move list with classification icons**.
- **Accuracy score** per player and a **summary report** (count of each move type, accuracy, estimated performance).
- **Opening name** from an ECO database.
- **"Retry mistake"** mode: the app returns to a position where you erred and lets you find the better move.
- Optional later: natural-language explanations of key moments.

### 5.3 Move classification: how it works

Chess.com's exact algorithm is proprietary. The community approach, which you can tune to feel similar, is based on **win probability**:

**Step 1: Convert centipawns to win probability.** One published formula (used by Lichess; verify against their documentation before relying on it):

```
winPercent(cp) = 50 + 50 * (2 / (1 + exp(-0.00368208 * cp)) - 1)
```

**Step 2: Measure how much win probability the move lost** (from the mover's point of view):

```
loss = winPercent(best move eval) - winPercent(eval after played move)
```

**Step 3: Map the loss to a label** (example starting thresholds, tune them by testing on real games):

| Label | Rule of thumb |
|---|---|
| Best | Played the engine's top move |
| Excellent | loss < ~2% |
| Good | loss < ~5% |
| Inaccuracy | loss ~5-10% |
| Mistake | loss ~10-20% |
| Blunder | loss > ~20% |
| Miss | Opponent blundered and the player failed to take advantage (best move would have been winning, played move was not) |
| Great | The only good move in a critical position (large gap between best and second-best move), or a move that swings the game |
| Brilliant | A good move that **sacrifices material** (e.g. loses material by static exchange) while the position is not already completely winning/lost before it, and the resulting eval stays good |
| Book | Move found in the opening database |

**Step 4: Accuracy.** One published approach (Lichess) converts each move's win-percentage drop into an accuracy value with a decaying exponential, then averages across the game (with some weighting). Implement a simple version first, such as `accuracy = 103.1668 * exp(-0.04354 * lossInWinPercent) - 3.1669` clamped to 0-100, and tune it against known examples. Check Lichess's open-source code for the exact details.

Brilliant/Great detection is the hardest part. Start with simple rules, test on famous games with known brilliant moves, and refine.

### 5.4 Technical notes

- Run analysis in a **background worker** so the UI stays responsive.
- Cache analysis results (e.g. SQLite) so reopening a game is instant.
- Parse engine `info` lines carefully: handle `score mate N`, `score cp N`, `lowerbound/upperbound`, `multipv`.
- Always handle engine crashes gracefully (restart, show an error).
- Use the engine's **side-to-move** perspective consistently; convert to White's perspective for the eval bar.

---

## 6. Testing Methodology (the most important section)

1. **Perft** for move generation correctness (zero tolerance).
2. **Unit tests** for FEN parsing, hashing, make/unmake round trips.
3. **Tactical test suites** (e.g. WAC, ERET) for quick sanity checks (not for measuring strength).
4. **SPRT testing** for every engine change:
   - Compare the new version vs the current best, thousands of games, balanced opening book, fixed time control (start with a fast one like 8+0.08 or 10+0.1).
   - Accept only if the SPRT concludes a gain (e.g. bounds `[0, 2]` Elo for gainers, `[-1.75, 0.25]` for simplifications).
5. **Regression testing:** periodically run the current version against a frozen older version and external engines.
6. **Log everything** in `docs/decisions.md`: what changed, why, the SPRT result.

> **Golden rule:** if it did not pass a statistical test, it did not improve the engine.

---

## 7. Compute and Budget Planning

| Need | Rough guidance |
|---|---|
| Game testing | A many-core CPU (16+ cores) is the single best investment; more cores = more games per hour |
| NNUE training | One decent GPU is enough to start; cloud GPUs by the hour work |
| Data generation | CPU heavy; scales with core count |
| Storage | Training datasets can reach hundreds of GB |
| Reaching Stockfish level | Expect needing far more testing and training compute than a hobby setup; plan for distributed testing or rented compute |

---

## 8. Working With DeepSeek AI

### 8.1 Principles

- **One task per prompt.** "Write the magic bitboard generation" is good. "Write the whole engine" is bad.
- **Always provide context:** paste the relevant section of this file plus the relevant existing code and function signatures.
- **Tests first.** Ask the AI to write the tests (or give it the perft table above), then the implementation.
- **Never trust, always verify.** AI-generated chess code often contains subtle bugs (en passant, castling through check, pins). Perft will catch them. AI-quoted constants, tables and numbers must be checked against authoritative sources.
- **Ask for explanations** of anything you don't understand. You will need to maintain this code.
- **Commit often.** Commit working states so you can revert bad AI changes.
- **One change = one test.** Do not let the AI change many things at once, or you will not know which change helped or hurt.

### 8.2 Prompt templates

**Starting a session**
```
You are helping me build a chess engine in Rust (UCI protocol) and a Tauri+React GUI.
Here is my project plan: [paste PROJECT.md or the relevant phase].
Current state: [what exists, what passes].
Today's task: [one specific task].
Constraints: [performance, style, no external crates except X].
Please explain your approach first, then give the code, then give the tests.
```

**Implementing a component**
```
Implement [component] for my Rust chess engine.
Existing types: [paste struct and function signatures].
Requirements: [precise behaviour].
It must pass these tests: [paste tests].
Prioritise correctness first, then performance. Explain any non-obvious design choices.
```

**Debugging**
```
My perft results are wrong.
Position: [FEN]. Expected at depth N: [x]. Got: [y].
Here is my move generation code: [paste].
Help me find the bug by suggesting a perft "divide" comparison approach and likely causes.
```

**Reviewing**
```
Review this code for correctness and performance bugs, especially around chess edge cases
(en passant, castling rights, promotion, pins, repetition, 50-move rule): [paste code].
```

**GUI tasks**
```
Build a React component using chessground and chess.js that [behaviour].
It must communicate with the engine via these Tauri commands: [list].
Show the full component and explain how state flows.
```

### 8.3 Suggested order of DeepSeek tasks

1. Project scaffold and CI
2. Position struct, FEN parse/print + tests
3. Zobrist hashing
4. Attack tables + magic bitboards
5. Pseudo-legal then legal move generation
6. Make/unmake + perft harness -> pass the perft table
7. UCI loop
8. Material + PST evaluation
9. Alpha-beta search -> quiescence -> TT -> ordering -> pruning (one per task, SPRT after each)
10. GUI board + play mode
11. PGN import + analysis pipeline + classification
12. NNUE training pipeline, then inference
13. Research phase

### 8.4 Warning signs of AI mistakes

- Code that "looks right" but has never been run: run it.
- Invented library functions or crate names: check documentation.
- Confident but wrong constants (magic numbers, perft values, rating-formula constants): verify independently.
- Silent behaviour changes when it "refactors": always diff and re-run all tests.

---

## 9. Timeline Summary

| Months | Engine | GUI |
|---|---|---|
| 0-2 | Setup, bitboards, move generation (perft), UCI | Board and play mode using Stockfish as the opponent |
| 2-4 | Strong alpha-beta search, SMP, tuning | PGN import, eval bar, eval graph |
| 4-6 | First NNUE, self-play loop | Move classification, accuracy, reports |
| 6-12 | Better nets, data, distributed testing | Polish, retry mode, opening names, bundle your engine |
| 12+ | Differentiator research; SPRT vs Stockfish | Maintenance, packaging, releases |

---

## 10. Risks and Mitigations

| Risk | Mitigation |
|---|---|
| Subtle move-generation bugs | Perft before everything else |
| "Improvements" that are really noise | Mandatory SPRT; log results |
| Compute cost | Start small, scale as milestones are hit; consider distributed testing |
| Scope creep in the GUI | Ship the MVP first; GUI must never block engine work |
| Over-reliance on AI-generated code | Tests, code review, understand every module |
| Licensing problems | Decide license early; do not copy GPL code unless your project is GPL |
| Motivation over a long project | Celebrate milestones M1-M6; each is a real achievement |

---

## 11. Resources to Study

- **Chess Programming Wiki** (chessprogramming.org): the encyclopedia of engine techniques, including perft results, magic bitboards, search and evaluation topics.
- **Stockfish** source and its blog posts (study ideas and architecture; mind the GPL).
- **nnue-pytorch documentation** (Stockfish's NNUE training docs).
- **Lc0** (Leela Chess Zero) documentation for the neural-network-search approach.
- **Lichess** open-source code, for analysis, accuracy and win-percentage formulas.
- **TalkChess / Computer Chess Club forums** and open-source engine repositories (e.g. Viridithas, Berserk, Ethereal, Obsidian, Alexandria) for how strong open engines are structured.
- **OpenBench** for distributed SPRT testing.

---

## 12. Glossary

- **UCI**: Universal Chess Interface, the text protocol between engines and GUIs.
- **FEN**: text notation of a single position. **PGN**: text format of a whole game.
- **Bitboard**: a 64-bit integer where each bit represents a square.
- **Perft**: counting all legal move sequences to a depth; used to verify move generation.
- **Alpha-beta**: the core search algorithm that ignores branches that cannot change the result.
- **Transposition table**: a cache of already-searched positions.
- **NNUE**: a small neural network evaluation designed for fast incremental CPU updates.
- **SPRT**: a statistical test that decides whether a change is a real improvement, using as few games as needed.
- **Elo**: a rating measure of playing strength.
- **Centipawn (cp)**: 1/100 of a pawn; the unit of engine evaluation.
- **MultiPV**: asking the engine for several best lines instead of one.

---

## 13. First Actions Checklist

- [ ] Create the repo with the layout in section 3
- [ ] Install Rust (or C++ toolchain), fastchess/cutechess-cli, a reference Stockfish
- [ ] Commit this file as `PROJECT.md`
- [ ] Phase 1 task 1 with DeepSeek: Position struct + FEN parsing + tests
- [ ] In parallel: scaffold the Tauri + React GUI with a static board and Stockfish as the opponent
- [ ] Start `docs/decisions.md`
