#!/usr/bin/env python3
"""Tune bounded UCI search parameters with paired Fastchess SPSA experiments."""

from __future__ import annotations

import argparse
import json
import math
import random
import re
import subprocess
import sys
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Sequence


PARAMETERS = {
    "AspirationWindow": (100, 25, 300),
    "NullMoveBaseReduction": (2, 1, 3),
    "ReverseFutilityMargin": (90, 40, 160),
    "LmrDeepReduction": (2, 1, 3),
    "RazoringMargin": (200, 100, 400),
}
RUN_MATCH = Path(__file__).with_name("run_match.py")
TAG_PATTERN = re.compile(r'^\[([A-Za-z0-9_]+)\s+"((?:\\.|[^"])*)"\]$')


@dataclass(frozen=True)
class Experiment:
    plus: dict[str, int]
    minus: dict[str, int]
    signs: dict[str, int]
    perturbations: dict[str, int]


def parse_parameter(value: str) -> tuple[str, int]:
    name, separator, raw_value = value.partition("=")
    if not separator or name not in PARAMETERS:
        raise argparse.ArgumentTypeError(
            "parameter must be one of " + ", ".join(PARAMETERS)
        )
    try:
        number = int(raw_value)
    except ValueError as error:
        raise argparse.ArgumentTypeError("parameter value must be an integer") from error
    _, minimum, maximum = PARAMETERS[name]
    if not minimum <= number <= maximum:
        raise argparse.ArgumentTypeError(
            f"{name} must be between {minimum} and {maximum}"
        )
    return name, number


def perturb(
    parameters: dict[str, int],
    iteration: int,
    rng: random.Random,
    c_fraction: float,
    gamma: float = 0.101,
) -> Experiment:
    plus: dict[str, int] = {}
    minus: dict[str, int] = {}
    signs: dict[str, int] = {}
    perturbations: dict[str, int] = {}
    decay = (iteration + 1) ** gamma
    for name, value in parameters.items():
        _, minimum, maximum = PARAMETERS[name]
        sign = rng.choice((-1, 1))
        amount = max(1, round((maximum - minimum) * c_fraction / decay))
        plus[name] = min(maximum, max(minimum, value + sign * amount))
        minus[name] = min(maximum, max(minimum, value - sign * amount))
        signs[name] = sign
        perturbations[name] = amount
    return Experiment(plus, minus, signs, perturbations)


def candidate_score_from_pgn(path: Path) -> tuple[float, int]:
    scores = {"1-0": 1.0, "0-1": 0.0, "1/2-1/2": 0.5}
    points = 0.0
    games = 0
    tags: dict[str, str] = {}

    def finish_game() -> None:
        nonlocal points, games, tags
        if not tags:
            return
        result = tags.get("Result")
        white = tags.get("White")
        black = tags.get("Black")
        if result not in scores or white not in {"Candidate", "Baseline"} or black not in {
            "Candidate",
            "Baseline",
        }:
            raise ValueError(f"PGN contains incomplete or invalid game tags: {tags}")
        candidate_white_score = scores[result]
        points += candidate_white_score if white == "Candidate" else 1.0 - candidate_white_score
        games += 1
        tags = {}

    for line in path.read_text(encoding="utf-8").splitlines():
        match = TAG_PATTERN.match(line)
        if match:
            name, value = match.groups()
            if name == "Event" and tags.get("Result") is not None:
                finish_game()
            tags[name] = value.replace(r"\"", '"').replace(r"\\", "\\")
        elif not line.strip() and tags.get("Result") is not None:
            finish_game()
    finish_game()
    if games == 0:
        raise ValueError(f"no completed Candidate-vs-Baseline games found in {path}")
    return points / games, games


def score_to_elo(score: float) -> float:
    clipped = min(0.999, max(0.001, score))
    return 400.0 * math.log10(clipped / (1.0 - clipped))


def update_parameters(
    parameters: dict[str, int],
    experiment: Experiment,
    plus_score: float,
    minus_score: float,
    iteration: int,
    a_fraction: float,
    alpha: float = 0.602,
    stability: float = 10.0,
) -> dict[str, int]:
    next_parameters = dict(parameters)
    elo_difference = score_to_elo(plus_score) - score_to_elo(minus_score)
    a_decay = (stability + iteration + 1) ** alpha
    for name, value in parameters.items():
        _, minimum, maximum = PARAMETERS[name]
        span = maximum - minimum
        a = span * a_fraction
        observed_distance = experiment.plus[name] - experiment.minus[name]
        if observed_distance == 0:
            continue
        gradient = elo_difference / observed_distance
        updated = round(value + (a / a_decay) * gradient)
        next_parameters[name] = min(maximum, max(minimum, updated))
    return next_parameters


def _append_json_line(path: Path, value: object) -> None:
    with path.open("a", encoding="utf-8") as output:
        output.write(json.dumps(value, sort_keys=True) + "\n")
        output.flush()


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", required=True, type=Path, help="release engine executable")
    parser.add_argument("--openings", required=True, type=Path, help="diverse EPD or PGN opening suite")
    parser.add_argument("--opening-format", choices=("epd", "pgn"), default="epd")
    parser.add_argument("--nodes", type=int, required=True, help="per-move node limit")
    parser.add_argument("--iterations", type=int, default=20)
    parser.add_argument("--rounds", type=int, default=20, help="paired-color rounds per perturbation")
    parser.add_argument("--concurrency", type=int, default=1)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--a-fraction", type=float, default=0.1)
    parser.add_argument("--c-fraction", type=float, default=0.1)
    parser.add_argument("--initial", action="append", type=parse_parameter, default=[])
    parser.add_argument("--fastchess", default="fastchess")
    parser.add_argument("--output-dir", required=True, type=Path)
    args = parser.parse_args(argv)

    if not args.engine.is_file():
        parser.error(f"engine does not exist: {args.engine}")
    if not args.openings.is_file():
        parser.error(f"opening suite does not exist: {args.openings}")
    if args.nodes <= 0 or args.iterations <= 0 or args.rounds <= 0 or args.concurrency <= 0:
        parser.error("--nodes, --iterations, --rounds, and --concurrency must be positive")
    if args.seed < 0:
        parser.error("--seed must not be negative")
    if not 0 < args.a_fraction <= 1 or not 0 < args.c_fraction <= 0.5:
        parser.error("--a-fraction must be in (0, 1] and --c-fraction in (0, 0.5]")
    if len({name for name, _ in args.initial}) != len(args.initial):
        parser.error("each --initial parameter may be specified only once")
    output_dir = args.output_dir.expanduser().resolve()
    if output_dir.exists():
        if not output_dir.is_dir() or any(output_dir.iterdir()):
            parser.error(f"output directory must be empty: {output_dir}")
    args.output_dir = output_dir
    return args


def run(args: argparse.Namespace) -> int:
    args.output_dir.mkdir(parents=True, exist_ok=True)
    history_path = args.output_dir / "history.jsonl"
    parameters = {name: defaults[0] for name, defaults in PARAMETERS.items()}
    parameters.update(dict(args.initial))
    rng = random.Random(args.seed)
    _append_json_line(
        history_path,
        {
            "type": "configuration",
            "created_at": datetime.now(timezone.utc).isoformat(),
            "engine": str(args.engine.resolve()),
            "openings": str(args.openings.resolve()),
            "nodes": args.nodes,
            "iterations": args.iterations,
            "paired_rounds": args.rounds,
            "seed": args.seed,
            "a_fraction": args.a_fraction,
            "c_fraction": args.c_fraction,
            "stability": max(1.0, args.iterations * 0.1),
            "initial_parameters": parameters,
        },
    )
    for iteration in range(args.iterations):
        experiment = perturb(parameters, iteration, rng, args.c_fraction)
        output = args.output_dir / f"iteration-{iteration + 1:04}.log"
        command = [
            sys.executable,
            str(RUN_MATCH),
            "--candidate",
            str(args.engine.resolve()),
            "--baseline",
            str(args.engine.resolve()),
            "--openings",
            str(args.openings.resolve()),
            "--opening-format",
            args.opening_format,
            "--nodes",
            str(args.nodes),
            "--rounds",
            str(args.rounds),
            "--concurrency",
            str(args.concurrency),
            "--seed",
            str(args.seed),
            "--fastchess",
            args.fastchess,
            "--output",
            str(output),
        ]
        for name in PARAMETERS:
            command.extend(["--candidate-option", f"{name}={experiment.plus[name]}"])
            command.extend(["--baseline-option", f"{name}={experiment.minus[name]}"])

        print(
            f"Iteration {iteration + 1}/{args.iterations}: "
            f"plus={experiment.plus} minus={experiment.minus}",
            flush=True,
        )
        result = subprocess.run(command, check=False)
        if result.returncode != 0:
            _append_json_line(
                history_path,
                {
                    "type": "failed_iteration",
                    "iteration": iteration + 1,
                    "exit_code": result.returncode,
                    "command": command,
                },
            )
            return result.returncode

        pgn = Path(str(output) + ".pgn")
        score, games = candidate_score_from_pgn(pgn)
        expected_games = args.rounds * 2
        if games != expected_games:
            raise ValueError(
                f"iteration {iteration + 1} completed {games} games; expected {expected_games}"
            )
        next_parameters = update_parameters(
            parameters,
            experiment,
            score,
            1.0 - score,
            iteration,
            args.a_fraction,
            stability=max(1.0, args.iterations * 0.1),
        )
        record = {
            "type": "iteration",
            "iteration": iteration + 1,
            "seed": args.seed,
            "plus_parameters": experiment.plus,
            "minus_parameters": experiment.minus,
            "perturbation_signs": experiment.signs,
            "perturbation_sizes": experiment.perturbations,
            "plus_score": score,
            "minus_score": 1.0 - score,
            "plus_elo_estimate": score_to_elo(score),
            "minus_elo_estimate": score_to_elo(1.0 - score),
            "games": games,
            "next_parameters": next_parameters,
            "pgn": str(pgn),
        }
        _append_json_line(history_path, record)
        parameters = next_parameters
        print(
            f"Observed candidate score {score:.3f} over {games} games; "
            f"next parameters: {parameters}",
            flush=True,
        )
    return 0


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        return run(args)
    except (OSError, ValueError) as error:
        print(f"SPSA runner error: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
