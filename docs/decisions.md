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
