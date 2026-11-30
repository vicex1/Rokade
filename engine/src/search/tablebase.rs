use std::sync::Mutex;

use shakmaty::{fen::Fen, CastlingMode, Chess, Position as ShakmatyPosition};
use shakmaty_syzygy::{SyzygyError, Tablebase};

use crate::{
    board::{CastlingRights, Move, Position},
    movegen::generate_legal_moves,
    uci::move_to_uci,
};

const TABLEBASE_SCORE: i32 = 20_000;

pub(crate) struct SyzygyTablebases {
    tablebase: Mutex<Tablebase<Chess>>,
    max_pieces: usize,
}

impl SyzygyTablebases {
    pub(crate) fn load(path_list: &str) -> Result<Self, String> {
        let mut tablebase = Tablebase::new();
        let mut file_count = 0;
        for path in std::env::split_paths(path_list) {
            file_count += tablebase
                .add_directory(&path)
                .map_err(|error| format!("could not load {}: {error}", path.display()))?;
        }
        if file_count == 0 {
            return Err("no Syzygy table files found in the configured directories".to_owned());
        }
        let max_pieces = tablebase.max_pieces();
        Ok(Self {
            tablebase: Mutex::new(tablebase),
            max_pieces,
        })
    }

    pub(crate) fn probe_root(&self, position: &Position) -> Result<Option<(Move, i32)>, String> {
        if position.occupied().count_ones() as usize > self.max_pieces
            || position.castling_rights() != CastlingRights::default()
            || position.en_passant_square().is_some()
        {
            return Ok(None);
        }

        let fen = position.to_fen();
        let setup = fen
            .parse::<Fen>()
            .map_err(|error| format!("could not convert position for Syzygy: {error}"))?;
        let chess = setup
            .into_position(CastlingMode::Standard)
            .map_err(|error| format!("could not convert position for Syzygy: {error}"))?;
        let tablebase = self
            .tablebase
            .lock()
            .map_err(|_| "Syzygy tablebase lock was poisoned".to_owned())?;

        let best_move = match tablebase.best_move(&chess) {
            Ok(Some((mv, _))) => mv,
            Ok(None) => return Ok(None),
            Err(error) if expected_probe_miss(&error) => return Ok(None),
            Err(error) => return Err(format!("Syzygy probe failed: {error}")),
        };
        let best_move_uci = best_move.to_uci(chess.castles().mode()).to_string();
        let mut engine_position = position.clone();
        let legal_moves = generate_legal_moves(&mut engine_position)
            .map_err(|error| format!("could not generate legal moves for Syzygy: {error}"))?;
        let Some(engine_move) = legal_moves
            .into_iter()
            .find(|mv| move_to_uci(*mv) == best_move_uci)
        else {
            return Err(format!(
                "Syzygy returned a move that is not legal in the engine position: {best_move_uci}"
            ));
        };

        let score = tablebase
            .probe_wdl(&chess)
            .map_err(|error| format!("Syzygy WDL probe failed: {error}"))?
            .signum()
            * TABLEBASE_SCORE;
        Ok(Some((engine_move, score)))
    }
}

fn expected_probe_miss(error: &SyzygyError) -> bool {
    matches!(
        error,
        SyzygyError::Castling | SyzygyError::TooManyPieces | SyzygyError::MissingTable { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::{SyzygyTablebases, Tablebase};
    use crate::board::Position;
    use std::sync::Mutex;

    #[test]
    fn skips_positions_syzygy_cannot_represent() {
        let tablebases = SyzygyTablebases {
            tablebase: Mutex::new(Tablebase::new()),
            max_pieces: 7,
        };
        let position = Position::from_fen("7k/8/8/8/8/8/8/KQ6 w K - 0 1").expect("valid FEN");

        assert!(tablebases.probe_root(&position).unwrap().is_none());
    }

    #[test]
    fn skips_positions_with_more_pieces_than_loaded_tables() {
        let tablebases = SyzygyTablebases {
            tablebase: Mutex::new(Tablebase::new()),
            max_pieces: 0,
        };
        let position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
                .expect("valid FEN");

        assert!(tablebases.probe_root(&position).unwrap().is_none());
    }
}
