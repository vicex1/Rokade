# Engine match testing

The match runner uses only the Python standard library and delegates game
management to `fastchess`.

Run its tests from the repository root:

```sh
python3 -m unittest discover -s testing/scripts -p 'test_*.py'
```

Build the candidate engine, then compare it against a known-good engine using a
balanced, varied opening suite:

```sh
cargo build --release --manifest-path engine/Cargo.toml
python3 testing/scripts/run_match.py \
  --candidate engine/target/release/chess-engine \
  --baseline /path/to/baseline-engine \
  --openings testing/books/varied-openings.epd \
  --nodes 20000 \
  --rounds 1000 \
  --concurrency 1 \
  --seed 1 \
  --sprt --elo0 0 --elo1 2 --alpha 0.05 --beta 0.05 \
  --output testing/results/search-change.log
```

Use `--tc 5+0.05` instead of `--nodes` for a time-control match. Per-engine
UCI options can be set with repeated `--candidate-option NAME=VALUE` or
`--baseline-option NAME=VALUE` arguments. Each round is a two-game color pair;
the opening order is randomized from the supplied suite using `--seed`.
`--maxmoves` is available only as a quick-run safeguard; do not use it for
strength acceptance testing.

The checked-in `testing/books/varied-openings.epd` contains 24 varied opening
positions for repeatable initial comparisons. It is a starter suite, not a
large tournament book; use a larger balanced suite for rating or acceptance
tests.

The runner refuses to overwrite an existing log, PGN, metadata, or Fastchess
resume-config file. It streams Fastchess output to the terminal and log, writes
games in UCI PGN notation next to the log, and records the exact command and
configuration in a JSON sidecar. A run without `--sprt` is a fixed-size match,
not a significance test. A useful strength test needs a sufficiently large,
balanced opening suite, identical hardware and limits, and a suitable prior
engine build as the baseline; the runner does not create that evidence
automatically.

## SPSA search tuning

The engine exposes these bounded UCI spin options for SPSA:

| Option | Default | Range |
|---|---:|---:|
| `AspirationWindow` | 100 | 25–300 |
| `NullMoveBaseReduction` | 2 | 1–3 |
| `ReverseFutilityMargin` | 90 | 40–160 |
| `LmrDeepReduction` | 2 | 1–3 |
| `RazoringMargin` | 200 | 100–400 |

Run tuning against a broad opening suite. Each iteration compares randomly
perturbed parameter vectors in paired-color games, then appends the scores and
next bounded vector to `history.jsonl`:

```sh
python3 testing/scripts/run_spsa.py \
  --engine engine/target/release/chess-engine \
  --openings testing/books/varied-openings.epd \
  --nodes 20000 \
  --iterations 20 \
  --rounds 20 \
  --seed 1 \
  --output-dir testing/results/spsa-run-001
```

The output directory must be empty or new. The default budget is 40 games per
iteration (20 paired rounds); use larger round counts for lower-noise tuning.
SPSA is a tuning aid, not acceptance evidence: validate the resulting settings
with a fresh, varied-opening SPRT against the prior engine. There is not yet a
resume mode; the history records each completed vector so experiments can be
continued explicitly with selected `--initial Name=Value` options in a new
output directory.
