import argparse
import unittest
from pathlib import Path

from run_match import MatchConfig, _validate_sprt, build_command, parse_option, pgn_path_for


class MatchCommandTests(unittest.TestCase):
    def setUp(self):
        self.config = MatchConfig(
            fastchess="/usr/bin/fastchess",
            candidate=Path("/tmp/candidate engine"),
            baseline=Path("/tmp/baseline"),
            openings=Path("/tmp/openings.epd"),
            opening_format="epd",
            output=Path("/tmp/match.log"),
            nodes=10_000,
            time_control=None,
            rounds=120,
            concurrency=2,
            maxmoves=8,
            seed=17,
            candidate_options=(("Threads", "2"), ("SyzygyPath", "/tmp/table bases")),
            baseline_options=(),
            sprt=(0.0, 2.0, 0.05, 0.05),
        )

    def test_builds_paired_randomized_sprt_command_without_a_shell(self):
        command = build_command(self.config, Path("/tmp/match.pgn"))

        self.assertIn("cmd=/tmp/candidate engine", command)
        self.assertIn("nodes=10000", command)
        self.assertIn("option.Threads=2", command)
        self.assertIn("option.SyzygyPath=/tmp/table bases", command)
        self.assertIn("file=/tmp/openings.epd", command)
        self.assertIn("order=random", command)
        self.assertEqual(command[command.index("-games") + 1], "2")
        self.assertIn("model=logistic", command)
        self.assertIn("-maxmoves", command)
        self.assertEqual(command[command.index("-maxmoves") + 1], "8")
        self.assertIn("outname=/tmp/match.log.fastchess.json", command)
        self.assertNotIn("-each", command)

    def test_time_control_is_applied_to_both_engines(self):
        timed = MatchConfig(
            **{
                **self.config.__dict__,
                "nodes": None,
                "time_control": "5+0.05",
                "sprt": None,
            }
        )

        command = build_command(timed, Path("/tmp/match.pgn"))

        self.assertIn("-each", command)
        self.assertIn("tc=5+0.05", command)
        self.assertNotIn("-sprt", command)

    def test_option_parser_preserves_values_and_rejects_bad_names(self):
        self.assertEqual(
            parse_option("SyzygyPath=/path/to/tables"),
            ("SyzygyPath", "/path/to/tables"),
        )
        with self.assertRaises(argparse.ArgumentTypeError):
            parse_option("option name=1")

    def test_pgn_output_is_appended_without_colliding_with_log_name(self):
        self.assertEqual(pgn_path_for(Path("/tmp/match.log")), Path("/tmp/match.log.pgn"))
        self.assertEqual(pgn_path_for(Path("/tmp/match.pgn")), Path("/tmp/match.pgn.pgn"))

    def test_sprt_requires_valid_bounds_and_error_rates(self):
        _validate_sprt(0, 2, 0.05, 0.05)
        with self.assertRaises(ValueError):
            _validate_sprt(2, 0, 0.05, 0.05)
        with self.assertRaises(ValueError):
            _validate_sprt(0, 2, 1, 0.05)


if __name__ == "__main__":
    unittest.main()
