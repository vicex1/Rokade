#!/usr/bin/env python3
"""Run a reproducible, paired-color engine match with fastchess."""

from __future__ import annotations

import argparse
import json
import shlex
import shutil
import subprocess
import sys
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Sequence


@dataclass(frozen=True)
class MatchConfig:
    fastchess: str
    candidate: Path
    baseline: Path
    openings: Path
    opening_format: str
    output: Path
    nodes: int | None
    time_control: str | None
    rounds: int
    concurrency: int
    maxmoves: int | None
    seed: int
    candidate_options: tuple[tuple[str, str], ...]
    baseline_options: tuple[tuple[str, str], ...]
    sprt: tuple[float, float, float, float] | None


def parse_option(value: str) -> tuple[str, str]:
    name, separator, option_value = value.partition("=")
    if not separator or not name or any(character.isspace() for character in name):
        raise argparse.ArgumentTypeError("options must use NAME=VALUE with no spaces in NAME")
    return name, option_value


def pgn_path_for(output: Path) -> Path:
    return output.with_name(output.name + ".pgn")


def resolve_executable(value: str, label: str) -> str:
    executable = shutil.which(value)
    if executable is None:
        raise ValueError(f"{label} executable not found or not executable: {value}")
    return str(Path(executable).resolve())


def _engine_arguments(
    executable: Path,
    name: str,
    options: Sequence[tuple[str, str]],
    nodes: int | None,
) -> list[str]:
    arguments = [
        "-engine",
        f"cmd={executable}",
        f"name={name}",
        "proto=uci",
    ]
    if nodes is not None:
        arguments.append(f"nodes={nodes}")
    arguments.extend(
        f"option.{option_name}={option_value}"
        for option_name, option_value in options
    )
    return arguments


def build_command(config: MatchConfig, pgn_path: Path) -> list[str]:
    command = [config.fastchess]
    command.extend(
        _engine_arguments(
            config.candidate,
            "Candidate",
            config.candidate_options,
            config.nodes,
        )
    )
    command.extend(
        _engine_arguments(
            config.baseline,
            "Baseline",
            config.baseline_options,
            config.nodes,
        )
    )
    if config.time_control is not None:
        command.extend(["-each", f"tc={config.time_control}"])
    command.extend(
        [
            "-openings",
            f"file={config.openings}",
            f"format={config.opening_format}",
            "order=random",
            "-srand",
            str(config.seed),
            "-rounds",
            str(config.rounds),
            "-games",
            "2",
            "-concurrency",
            str(config.concurrency),
            "-pgnout",
            f"file={pgn_path}",
            "notation=uci",
            "append=false",
            "-config",
            f"outname={config.output.with_suffix(config.output.suffix + '.fastchess.json')}",
        ]
    )
    if config.maxmoves is not None:
        command.extend(["-maxmoves", str(config.maxmoves)])
    if config.sprt is not None:
        elo0, elo1, alpha, beta = config.sprt
        command.extend(
            [
                "-sprt",
                f"elo0={elo0}",
                f"elo1={elo1}",
                f"alpha={alpha}",
                f"beta={beta}",
                "model=logistic",
            ]
        )
    return command


def _validate_sprt(elo0: float, elo1: float, alpha: float, beta: float) -> None:
    if elo0 >= elo1:
        raise ValueError("SPRT elo0 must be less than elo1")
    if not 0 < alpha < 1 or not 0 < beta < 1:
        raise ValueError("SPRT alpha and beta must be strictly between 0 and 1")


def parse_args(argv: Sequence[str] | None = None) -> tuple[MatchConfig, Path]:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", required=True, type=Path, help="candidate engine executable")
    parser.add_argument("--baseline", required=True, type=Path, help="baseline engine executable")
    parser.add_argument("--openings", required=True, type=Path, help="diverse EPD or PGN opening suite")
    parser.add_argument("--opening-format", choices=("epd", "pgn"), default="epd")
    limits = parser.add_mutually_exclusive_group(required=True)
    limits.add_argument("--nodes", type=int, help="per-move node limit for both engines")
    limits.add_argument("--tc", dest="time_control", help="fastchess time control, e.g. 5+0.05")
    parser.add_argument("--rounds", type=int, default=1000, help="maximum paired rounds (default: 1000)")
    parser.add_argument("--concurrency", type=int, default=1)
    parser.add_argument("--maxmoves", type=int, help="optional per-game move cap for quick checks")
    parser.add_argument("--seed", type=int, default=1, help="opening randomization seed")
    parser.add_argument("--fastchess", default="fastchess", help="fastchess executable")
    parser.add_argument("--candidate-option", action="append", type=parse_option, default=[])
    parser.add_argument("--baseline-option", action="append", type=parse_option, default=[])
    parser.add_argument("--sprt", action="store_true", help="enable SPRT with logistic Elo model")
    parser.add_argument("--elo0", type=float, default=0.0, help="SPRT lower Elo bound (default: 0)")
    parser.add_argument("--elo1", type=float, default=2.0, help="SPRT upper Elo bound (default: 2)")
    parser.add_argument("--alpha", type=float, default=0.05, help="SPRT type-I error (default: 0.05)")
    parser.add_argument("--beta", type=float, default=0.05, help="SPRT type-II error (default: 0.05)")
    parser.add_argument("--output", required=True, type=Path, help="new path for the console log")
    args = parser.parse_args(argv)

    if args.nodes is not None and args.nodes <= 0:
        parser.error("--nodes must be greater than zero")
    if args.rounds <= 0 or args.concurrency <= 0:
        parser.error("--rounds and --concurrency must be greater than zero")
    if args.maxmoves is not None and args.maxmoves <= 0:
        parser.error("--maxmoves must be greater than zero")
    if args.seed < 0:
        parser.error("--seed must not be negative")
    if args.time_control is not None and not args.time_control.strip():
        parser.error("--tc must not be empty")
    if args.sprt:
        try:
            _validate_sprt(args.elo0, args.elo1, args.alpha, args.beta)
        except ValueError as error:
            parser.error(str(error))

    try:
        candidate = Path(resolve_executable(str(args.candidate), "candidate"))
        baseline = Path(resolve_executable(str(args.baseline), "baseline"))
        fastchess = resolve_executable(args.fastchess, "fastchess")
    except ValueError as error:
        parser.error(str(error))
    openings = args.openings.expanduser().resolve()
    if not openings.is_file():
        parser.error(f"opening suite does not exist: {openings}")

    output = args.output.expanduser().resolve()
    pgn_path = pgn_path_for(output)
    metadata_path = output.with_suffix(output.suffix + ".json")
    fastchess_config_path = output.with_suffix(output.suffix + ".fastchess.json")
    collisions = [
        path
        for path in (output, pgn_path, metadata_path, fastchess_config_path)
        if path.exists()
    ]
    if collisions:
        parser.error("refusing to overwrite existing output: " + ", ".join(map(str, collisions)))

    sprt = (args.elo0, args.elo1, args.alpha, args.beta) if args.sprt else None
    config = MatchConfig(
        fastchess=fastchess,
        candidate=candidate,
        baseline=baseline,
        openings=openings,
        opening_format=args.opening_format,
        output=output,
        nodes=args.nodes,
        time_control=args.time_control,
        rounds=args.rounds,
        concurrency=args.concurrency,
        maxmoves=args.maxmoves,
        seed=args.seed,
        candidate_options=tuple(args.candidate_option),
        baseline_options=tuple(args.baseline_option),
        sprt=sprt,
    )
    return config, pgn_path


def run(config: MatchConfig, pgn_path: Path) -> int:
    config.output.parent.mkdir(parents=True, exist_ok=True)
    command = build_command(config, pgn_path)
    started_at = datetime.now(timezone.utc)
    return_code: int
    with config.output.open("x", encoding="utf-8") as log:
        log.write(f"Started: {started_at.isoformat()}\n")
        log.write(f"Command: {shlex.join(command)}\n\n")
        log.flush()
        try:
            process = subprocess.Popen(
                command,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                encoding="utf-8",
                errors="replace",
                bufsize=1,
            )
        except OSError as error:
            log.write(f"Could not start fastchess: {error}\n")
            return_code = 127
        else:
            assert process.stdout is not None
            try:
                for line in process.stdout:
                    print(line, end="")
                    log.write(line)
                return_code = process.wait()
            except KeyboardInterrupt:
                process.terminate()
                return_code = process.wait()
                log.write("\nInterrupted by user.\n")

    metadata = {
        "started_at": started_at.isoformat(),
        "finished_at": datetime.now(timezone.utc).isoformat(),
        "exit_code": return_code,
        "command": command,
        "config": {
            **asdict(config),
            "candidate": str(config.candidate),
            "baseline": str(config.baseline),
            "openings": str(config.openings),
            "output": str(config.output),
            "candidate_options": list(config.candidate_options),
            "baseline_options": list(config.baseline_options),
        },
        "pgn": str(pgn_path),
        "fastchess_resume_config": str(
            config.output.with_suffix(config.output.suffix + ".fastchess.json")
        ),
    }
    metadata_path = config.output.with_suffix(config.output.suffix + ".json")
    metadata_path.write_text(json.dumps(metadata, indent=2) + "\n", encoding="utf-8")
    return return_code


def main(argv: Sequence[str] | None = None) -> int:
    config, pgn_path = parse_args(argv)
    try:
        return run(config, pgn_path)
    except OSError as error:
        print(f"match runner I/O error: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
