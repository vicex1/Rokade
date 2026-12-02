# Design Decisions and Test Results

Record each design choice, experiment, and engine-strength test here.

## Log

### Position and FEN

- Represent piece placement as one `u64` bitboard per color and piece kind.
- Parse and serialize six-field FEN, validating placement, side to move, castling rights, en passant rank, and move clocks.
- Verification: `cargo test --manifest-path engine/Cargo.toml` passed all 4 FEN integration tests.

### Zobrist hashing

- Generate reproducible piece, side-to-move, castling-right, and en passant-file keys from a fixed seed.
- Cache the position key and update it when pieces or hashed state change; halfmove and fullmove clocks are not part of the key.
- Verify incremental updates against a full recomputation in tests.
- Verification: all 6 FEN/hash integration tests pass; Clippy passes with warnings denied.

### Attack generation

- Add pawn, knight, king, rook, bishop, and queen attack masks plus square-attack detection.
- Use ray stepping as the reference and magic multipliers for rook/bishop lookup tables, initialized once.
- Generate multipliers with `cargo run --release --manifest-path engine/Cargo.toml --example generate_magics`.
- Verification: all 12 tests pass, including exhaustive occupancy comparisons for every rook and bishop square; Clippy passes with warnings denied.

### Legal moves and perft

- Add pseudo-legal move generation, king-safety filtering, reversible move state, promotions, castling, and en passant.
- Check the six positions on the Chess Programming Wiki Perft Results page, including the plan's start, Kiwipete, and position 3 references.
- Reference: https://www.chessprogramming.org/Perft_Results
- Verification: the full reference perft suite passes in release mode; run it with `cargo test --release --manifest-path engine/Cargo.toml --test perft full_reference_perft_suite -- --ignored`.

### UCI and playable baseline

- Add a UCI stdin/stdout loop for readiness, positions, timed/depth/node searches, stopping, and quitting.
- Use side-to-move material and piece-square scoring with iterative-deepening alpha-beta and basic capture/promotion ordering.
- Verification: `cargo test --manifest-path engine/Cargo.toml`; a live UCI process completed depth-limited and stopped searches.
- Run from the repository root with `cargo run --manifest-path engine/Cargo.toml`; build a GUI-ready binary with `cargo build --release --manifest-path engine/Cargo.toml` (`engine/target/release/chess-engine`).
- Fastchess 1.8.3-alpha's UCI compliance check passed. A 1,000-game match against Stockfish 19 at `1+0.01`, capped at 2,000 nodes per move, had no illegal moves, crashes, or timeouts; the result was 996 losses and 4 draws, with every game starting from the initial position (no opening book).
- A faster `0.2+0.002` clock caused timeouts for both engines, so it is unsuitable for this match configuration.
- This validates protocol reliability, not playing strength. The baseline still lacks a transposition table and quiescence search.

### Principal Variation Search

- Search the first move with a full alpha-beta window, then later moves with null windows; re-search moves that improve alpha without reaching beta. Reuse the previous iteration's principal variation for move ordering.
- On the starting position, the depth-3 score and move stayed unchanged while nodes fell from 1,956 to 718; at depth 5, nodes fell from 150,437 to 133,716.
- These fixed-depth node counts validate search correctness and work reduction, not playing-strength gains; no PVS-vs-baseline match has been run yet.

### Aspiration windows

- At depths after the first, search around the previous iteration's score with a 100-centipawn window; widen only the failed bound, doubling the margin until the score is inside the window.
- On the starting position at depth 5, the score and best move remained +96 cp and `e2e4`; nodes decreased from 133,716 with PVS alone to 133,033 with aspiration windows.
- This fixed-depth comparison is not a playing-strength result; no SPRT match has been run.

### Quiescence search

- At nominal depth zero, search captures and promotions to stabilize the evaluation. When in check, search all legal evasions rather than allowing a stand-pat score; cap quiescence at 32 plies.
- Start-position depth 5 now reports +20 cp and `b1c3` at 16,320 nodes; the evaluation differs from the pre-quiescence search, as expected from resolving leaf tactics.
- The depth-limited result is a correctness/performance check, not a playing-strength result; no SPRT match has been run.

### Transposition table

- Add a fixed 262,144-entry direct-mapped table storing the full Zobrist key, halfmove clock, depth, bound, score, and best move. Use exact/lower/upper bounds, mate-distance normalization, and hash-move ordering after the previous-iteration PV move.
- Match the halfmove clock because it is not part of the position's Zobrist key; avoid exact-score cutoffs at PV nodes to preserve full principal variations.
- On the starting position at depth 5, score and best move stayed +20 cp and `b1c3`; nodes fell from 16,320 to 13,146 with the table.
- This fixed-depth comparison is not a playing-strength result; no SPRT match has been run.

### Quiet move ordering

- Preserve PV/hash moves and MVV-LVA-style captures/promotions first; add two quiet killer moves per ply and a bounded history score updated on quiet beta cutoffs.
- On the starting position at depth 5, score and best move remained +20 cp and `b1c3`; nodes fell from 13,146 to 12,752.
- This fixed-depth comparison is not a playing-strength result; no SPRT match has been run.

### Null-move pruning

- In non-PV nodes, use a reduced null-window search when not in check, the side has non-pawn material, the depth and fifty-move clock allow it, and the window is not near mate. Do not allow consecutive null searches.
- The search-only null move toggles side-to-move, clears en passant, and updates the Zobrist key; unmaking restores the exact original position.
- On the starting position at depth 5, score and best move stayed +20 cp and `b1c3`; nodes fell from 12,752 to 4,530.
- This fixed-depth comparison is not a playing-strength result; no SPRT match has been run.

### Late-move reductions

- Reduce later quiet moves at sufficient depth, more for deeper/later moves; skip checks, tactical moves, killers, strong-history moves, and the preferred PV/hash move. Re-search at full depth if a reduced search improves alpha.
- On the starting position at depth 5, score and best move stayed +20 cp and `b1c3`; nodes fell from 4,530 to 2,960.
- This fixed-depth comparison is not a playing-strength result; no SPRT match has been run.

### Shallow pruning

- Add conservative reverse-futility pruning at depths up to 3, razoring with quiescence confirmation up to depth 2, and late quiet-move futility pruning. These require non-PV, non-check positions with non-pawn material and safe mate/clock windows.
- Tactical tests cover the reverse-futility cutoff and razoring confirmation. Start-position depth-5 score, best move, and node count were unchanged.
- No SPRT result has been run for this pruning.

### Check extensions

- Extend one ply when resolving check, with extensions limited to the first 64 plies so extended searches remain bounded; checking moves are never late-move-reduced.
- Start-position depth-5 score, best move, and node count were unchanged. UCI and check-evasion tests pass.
- This is not a playing-strength result; no SPRT match has been run.

### Countermove ordering

- Remember the quiet beta-cutoff response indexed by the previous move and prioritize that response in matching positions, after PV/hash moves, captures, and killers.
- Start-position depth-5 score and best move remained +20 cp and `b1c3`; node count remained 2,960.
- A focused test verifies that the learned response is prioritized for its matching previous move. Full tests and Clippy pass.
- No SPRT match has been run; this is not evidence of a playing-strength gain.

### Singular extensions

- For sufficiently deep nodes with a deep exact/lower-bound TT entry, search alternatives without the hash move at reduced depth. Extend the hash move by one ply only when the alternatives fail below the singular threshold.
- Verification searches disable null move and nested singular extensions, exclude the candidate move, and do not replace the position's TT entry. Tests cover exclusion, TT preservation, and exact position restoration.
- Start-position depth 6 completed at 0 cp with `b1c3` in 21,828 nodes; depth 5 remained unchanged at +20 cp, `b1c3`, and 2,960 nodes.
- This is a fixed-depth sanity check, not a comparison or strength result. No SPRT match has been run.

### Lazy SMP

- Add a UCI `Threads` spin option (default 1, maximum 64). Workers search independent position copies with local histories and a shared, synchronized transposition table; helper workers begin with different root-move ordering.
- Share cancellation, deadlines, and an atomic node budget across workers. Only the leader reports the principal search line; reported node counts include all workers.
- Start-position depth 5 returned the same +20 cp score and `b1c3` with one worker (2,960 nodes) and four workers (5,902 aggregate nodes). The higher aggregate is expected from concurrent searches and is not an Elo result.
- Full tests, Clippy, release build, and all 40 fastchess UCI compliance checks pass. No multi-thread SPRT match has been run.

### Syzygy tablebases

- Add optional Syzygy support through `shakmaty-syzygy` and UCI `SyzygyPath`. The engine loads table files from the configured path list and probes eligible root positions (within loaded piece-count coverage, without castling rights or en passant) for the recommended move and 50-move-aware WDL score.
- Missing material tables fall back to normal search; invalid paths and probe failures are surfaced as UCI `info string` errors. No tablebase files are bundled.
- The crate integration, unsupported-position guards, UCI option parsing, and fallback build are tested. No local Syzygy files were available, so a real endgame probe and its move choice remain unverified.

### Time management

- Parse UCI `movestogo` and allocate a soft per-move budget plus a hard deadline. Clock moves use a default horizon of 30 moves when `movestogo` is omitted, include 75% of the increment, reserve the greater of 10% or 50 ms (bounded by remaining time), and calculate soft time from the post-reserve budget. Hard time is capped at three times soft time. Fixed `movetime` reserves a small overhead margin.
- Stop at the next completed iteration after the soft deadline when the score and best move are stable. Extend the soft budget in increments, never past the hard deadline, when the best move changes or the score shifts by at least 100 cp.
- Tests cover time-budget parsing, zero `movestogo` rejection, the low-time safety reserve, stable soft-deadline stopping, and extension for a sharp score change. No time-control SPRT has been run.

### Threefold repetition

- Preserve position Zobrist keys while parsing UCI `position ... moves ...`; seed each search worker with that game history and append keys for searched moves.
- Count repetitions only within the reversible halfmove window; en passant differentiates positions only when a legal en passant capture exists. Check repetition before transposition-table cutoffs, and avoid storing scores that depend on repetition. Null-move searches insert a history barrier to avoid treating artificial positions as game repetitions.
- Tests cover UCI knight-cycle history, threefold draw scoring, the reversible window, unusable en passant rights, null-move barriers, and repetition-dependent transposition-table handling. No playing-strength SPRT has been run.

### Match runner

- Add a standard-library Python wrapper for paired-color Fastchess matches, node/time controls, per-engine UCI options, randomized EPD/PGN openings, and optional logistic-model SPRT. Save streamed output, UCI-notation PGNs, and JSON run metadata without overwriting existing result files.
- Unit tests cover command construction and SPRT validation; a two-game Fastchess smoke match with paths containing spaces produced the log, PGN, metadata, and resume config. The runner does not supply a balanced opening book or strength evidence by itself.

### SPSA parameter plumbing

- Expose bounded UCI spin options for the aspiration window, null-move base reduction, reverse-futility margin, deep LMR reduction, and razoring margin. Keep the existing defaults and test each option's accepted range.
- Add `testing/scripts/run_spsa.py` to generate seeded symmetric perturbations, run each plus/minus pair through the match runner against the same opening order, estimate the paired score difference from PGN results, clamp updates to parameter bounds, and append each completed iteration to JSONL history.
- Unit tests cover parameter ranges, reproducibility, PGN score parsing, and update direction. A full multi-iteration tuning run and the subsequent independent SPRT remain outstanding.

### Initial varied-opening Stockfish comparison

- Add a 24-position EPD starter suite to `testing/books/varied-openings.epd`; each position was generated from a legal opening line and checked with Stockfish 19.
- Run the current release against Stockfish 19 with Fastchess, paired colors, one thread each, 2,000 nodes per move, seed `20261201`, and 24 paired rounds (48 games). The engine scored 0 wins, 48 losses, and 0 draws; all games ended in mate.
- This is a useful diagnostic showing a substantial strength gap, not an Elo estimate or SPRT result. The opening suite and short match are too small for a rating claim; continue with tactical diagnosis and broader test coverage before any larger SPRT.
- Fastchess artifacts: `testing/results/current-vs-stockfish-20261201.log` and the adjacent `.pgn`, `.json`, and `.fastchess.json` files.

### SPSA pilot and fixed-size validation

- Run five 20-game SPSA perturbation matches at 2,000 nodes per move against the engine's own default parameters, reusing seed `20261201` for a consistent opening order. Candidate scores were 52.5%, 47.5%, 50.0%, 62.5%, and 47.5%; the variance confirms this pilot is too small to select settings.
- Test the best-scoring vector (`AspirationWindow=122`, `NullMoveBaseReduction=2`, `ReverseFutilityMargin=99`, `LmrDeepReduction=3`, `RazoringMargin=225`) against defaults for 100 games using seed `20261202`. It scored 49 points (36 wins, 38 losses, 26 draws), so there is no evidence to promote the vector.
- These fixed-size runs are exploratory only, use the same 24-position starter suite, and are not an SPRT or an Elo acceptance result. Pilot artifacts are in `testing/results/spsa-pilot-20261201/`; validation artifacts use the `testing/results/spsa-pilot-validation-20261202` prefix.

### Quiet-check tactical diagnosis

- A representative Stockfish PGN showed the engine choosing `10.f3` at 2,000 nodes and then allowing `...Qh4+`. The completed iteration was only depth 1; quiescence searched captures but not quiet checks.
- Search quiet checks only at the first quiescence ply, with regression tests for a quiet mate and the benchmark position. At 2,000 nodes the benchmark position now avoids `f2f3` and selects `g4g5`.
- Repeat the 48-game, 2,000-node Stockfish 19 match on the same opening suite and seed. The result remains 0 wins, 48 losses, 0 draws, so this fixes the identified tactical blind spot but does not establish a strength gain.
- Fastchess artifacts: `testing/results/current-quiet-checks-vs-stockfish-20261201.log` and the adjacent `.pgn`, `.json`, and `.fastchess.json` files.

### 1,000-game Stockfish match

- Run 500 paired-color rounds (1,000 total games) against Stockfish 19 at 2,000 nodes per move, one thread each, seed `20261201`, using the 24-position varied-opening EPD suite.
- Result: 0 wins, 1,000 losses, 0 draws. This saturated score does not produce a finite Elo estimate; treat it as a lower-bound result, not a rating.
- The combined PGN and match artifacts are in `testing/results/stockfish-1000-20261201/`; `match.pgn` contains all 1,000 games.

### Search measurements and weaker-anchor time controls

- In sampled starting and tactical positions, candidate NPS was roughly 160k–395k versus Stockfish's 220k–333k. At a 2,000-node cap in the position preceding the diagnosed tactical miss, the candidate completed depth 1 while Stockfish completed depth 7. These samples indicate that raw NPS alone does not explain the gap; completed depth at a fixed node budget is also important. UCI `info` reports completed iterations, so its last node count can be below the actual nodes consumed when the next iteration is interrupted.
- A bounded quiescence quiet-check extension fixed the specific `10.f3? Qh4+` miss in that position, but the repeated 48-game, 2,000-node match still scored 0 wins, 48 losses, and 0 draws. This is a tactical regression fix, not evidence of an overall strength gain. Alpha-beta pruning, move ordering, quiescence, and a transposition table were already present.
- Run two 20-game 10+0.1 pilots against Stockfish with `UCI_LimitStrength=true`: at `UCI_Elo=1320`, the candidate scored 19–1 with one time forfeit by each engine; at `UCI_Elo=1800`, it scored 9–11 with two time forfeits by each engine. Both samples are too small and include flags, so neither is a reliable rating.
- Increase the candidate's clock reserve from 5% (minimum 5 ms) to 10% (minimum 50 ms), and base soft time on the remaining usable budget. In a 20-game 10+0.1 recheck at `UCI_Elo=1800`, the candidate scored 10 wins, 9 losses, and 1 draw with no candidate time forfeits; Stockfish forfeited three games. The observed 52.5% score and nominal Elo are not rating evidence because the sample is small and the baseline flagged.
- Recheck artifacts: `testing/results/stockfish-1800-10+0.1-clockfix-20261202/`. A clean, larger time-control match still requires a stable anchor that does not forfeit.

### Legal move generation allocation reduction

- Compact legal moves into the pseudo-legal move vector instead of allocating a second vector for every call to `generate_legal_moves`.
- The full release perft suite passed before and after the change. The test runtime was 38.42 seconds before, then 36.99, 35.92, and 36.37 seconds across three runs after (median 36.37 seconds, about 5.3% faster than the single baseline run).
- This is an indicative move-generation result, not a search-speed or playing-strength result; the baseline has only one measurement and perft excludes evaluation and search.

### Quiescence tactical move generation

- Compact the first-ply forcing-move filter in place instead of allocating a second vector. At non-check quiescence nodes after the first ply, generate only legal captures and promotions rather than validating every quiet move. Track whether any legal move exists so quiet positions still evaluate normally and stalemate is still recognized. The first quiescence ply retains quiet-check searches, and checked nodes still generate every evasion.
- Regression tests cover en passant, quiet promotions, non-pawn moves to an en-passant target, quiet positions, stalemate, and existing check-evasion/quiet-check cases.
- On the release start position with `go nodes 1000000`, three runs before this change took 3.45, 3.17, and 3.16 seconds (median 3.17); three runs after took 2.90, 2.63, and 2.61 seconds (median 2.63, about 17% faster). Each run reported the same last completed depth (9) and best move (`g1f3`).
- This is a one-position fixed-node search benchmark, not strength evidence. UCI reports completed iterations, so the final reported node count is below the node budget when the next iteration is interrupted.

### Allocation-free move ordering

- Replace stable move sorting with `sort_unstable_by_key` to avoid the stable sort's temporary buffer at every search node. Equal-priority moves can change order, so keep move-priority regression tests and evaluate the search on several positions.
- In release `go nodes 1000000` checks, the start position completed depth 9 with stable sorting versus depth 10 with unstable sorting. A quiet-check position stayed at depth 8 with the same best move (`g4g5`), while its last completed iteration used 900,219 versus 847,075 nodes. Kiwipete stayed at depth 6 with the same best move (`d5e6`), using 987,752 versus 910,384 nodes.
- These are fixed-node search-efficiency comparisons; the reported node counts are for the last completed iteration, not total nodes consumed. They do not establish an Elo gain.

### Paired timed A/B pilot

- Compare the current release against clean baseline `1f92a734` on the 24-position opening suite at `5+0.05`, one game at a time, 20 paired rounds, seed `20261202`.
- The initial candidate scored 16 wins, 10 losses, and 14 draws (57.5%; Fastchess estimate `+52.51 +/- 91.33` Elo, LOS 87.94%). It had one time forfeit, an 18 ms overrun in game 30, so this run is contaminated.
- Increase the minimum clock reserve from 50 ms to 100 ms. The repeated 40-game pilot scored 11 wins, 11 losses, and 18 draws (50%; `0 +/- 85.06` Elo, LOS 50%) with no time forfeits.
- These small pilots do not establish a strength change or rating. Match logs and PGNs are in `testing/results/search-ab-20261202.log*` and `testing/results/search-ab-low-clock-20261202.log*`.

### Equal-node search SPRT

- Compare the optimized candidate against clean baseline `1f92a734` at 20,000 nodes per move, one thread, using 1,000 paired rounds from `stockfish-2moves-v1.epd` with seed `20261202`. The logistic SPRT tested 0 Elo against +2 Elo with alpha and beta both 0.05.
- All 2,000 games completed: 688 wins, 662 losses, and 650 draws (50.65% score). Fastchess estimated +4.52 +/- 11.57 Elo with 77.80% LOS. The final LLR was 0.20, well inside the -2.94/+2.94 decision bounds, so the test ended at its game limit without accepting either hypothesis.
- This is inconclusive, not evidence that the candidate is stronger. The node limit compares search quality at equal work and does not measure the wall-clock speed improvement.
- Full PGN, run metadata, and Fastchess output are in `testing/results/search-sprt-20261202.log*`.
