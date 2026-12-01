import argparse
import random
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from run_spsa import (
    PARAMETERS,
    candidate_score_from_pgn,
    parse_args,
    parse_parameter,
    perturb,
    run,
    score_to_elo,
    update_parameters,
)


class SpsaTests(unittest.TestCase):
    def test_parameter_parser_enforces_tunable_names_and_bounds(self):
        self.assertEqual(parse_parameter("AspirationWindow=125"), ("AspirationWindow", 125))
        with self.assertRaises(argparse.ArgumentTypeError):
            parse_parameter("Unknown=2")
        with self.assertRaises(argparse.ArgumentTypeError):
            parse_parameter("NullMoveBaseReduction=5")

    def test_perturbations_are_reproducible_and_clamped(self):
        parameters = {name: defaults[0] for name, defaults in PARAMETERS.items()}
        parameters["NullMoveBaseReduction"] = 3

        first = perturb(parameters, 0, random.Random(42), 0.1)
        second = perturb(parameters, 0, random.Random(42), 0.1)

        self.assertEqual(first, second)
        self.assertTrue(1 <= first.plus["NullMoveBaseReduction"] <= 3)
        self.assertNotEqual(first.plus, first.minus)

    def test_spsa_update_moves_with_score_signal_and_stays_in_bounds(self):
        parameters = {"AspirationWindow": 100}
        experiment = perturb(parameters, 0, random.Random(7), 0.1)
        updated = update_parameters(
            parameters,
            experiment,
            plus_score=0.6,
            minus_score=0.4,
            iteration=0,
            a_fraction=0.1,
        )
        self.assertGreater(updated["AspirationWindow"], 100)
        self.assertLessEqual(updated["AspirationWindow"], 300)
        self.assertEqual(score_to_elo(0.5), 0.0)

    def test_reads_paired_candidate_scores_from_pgn(self):
        pgn = """[Event "Fastchess"]
[White "Candidate"]
[Black "Baseline"]
[Result "1-0"]

1. e4 1-0

[Event "Fastchess"]
[White "Baseline"]
[Black "Candidate"]
[Result "1/2-1/2"]

1. d4 1/2-1/2
"""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "match.pgn"
            path.write_text(pgn, encoding="utf-8")
            score, games = candidate_score_from_pgn(path)

        self.assertEqual(score, 0.75)
        self.assertEqual(games, 2)

    def test_reuses_opening_seed_across_iterations(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            engine = root / "engine"
            openings = root / "openings.epd"
            engine.touch()
            openings.write_text("", encoding="utf-8")
            args = parse_args(
                [
                    "--engine",
                    str(engine),
                    "--openings",
                    str(openings),
                    "--nodes",
                    "100",
                    "--iterations",
                    "2",
                    "--rounds",
                    "2",
                    "--seed",
                    "7",
                    "--output-dir",
                    str(root / "results"),
                ]
            )
            with (
                patch(
                    "run_spsa.subprocess.run",
                    return_value=subprocess.CompletedProcess([], 0),
                ) as run_match,
                patch("run_spsa.candidate_score_from_pgn", return_value=(0.5, 4)),
            ):
                self.assertEqual(run(args), 0)

        seeds = [
            call.args[0][call.args[0].index("--seed") + 1]
            for call in run_match.call_args_list
        ]
        self.assertEqual(seeds, ["7", "7"])


if __name__ == "__main__":
    unittest.main()
