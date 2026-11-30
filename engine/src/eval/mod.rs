use crate::board::{Color, PieceKind, Position};

const PIECE_VALUES: [i32; 6] = [100, 320, 330, 500, 900, 0];

pub fn evaluate(position: &Position) -> i32 {
    let mut white_score = 0;

    for color in [Color::White, Color::Black] {
        let sign = if color == Color::White { 1 } else { -1 };
        for kind in [
            PieceKind::Pawn,
            PieceKind::Knight,
            PieceKind::Bishop,
            PieceKind::Rook,
            PieceKind::Queen,
            PieceKind::King,
        ] {
            let mut pieces = position.bitboard(color, kind);
            while pieces != 0 {
                let square = pieces.trailing_zeros() as u8;
                pieces &= pieces - 1;
                let relative_square = if color == Color::White {
                    square
                } else {
                    square ^ 56
                };
                let score =
                    PIECE_VALUES[kind_index(kind)] + piece_square_bonus(kind, relative_square);
                white_score += sign * score;
            }
        }
    }

    match position.side_to_move() {
        Color::White => white_score,
        Color::Black => -white_score,
    }
}

fn piece_square_bonus(kind: PieceKind, square: u8) -> i32 {
    let file = (square % 8) as i32;
    let rank = (square / 8) as i32;
    let center = 7 - ((file * 2 - 7).abs() + (rank * 2 - 7).abs()) / 2;

    match kind {
        PieceKind::Pawn => rank * 8 + center * 2,
        PieceKind::Knight => center * 8 - if rank == 0 { 16 } else { 0 },
        PieceKind::Bishop => rank * 2 + center * 4,
        PieceKind::Rook => {
            if rank == 6 {
                15
            } else {
                center
            }
        }
        PieceKind::Queen => center * 2,
        PieceKind::King => -center * 5 + if rank == 0 { 10 } else { 0 },
    }
}

const fn kind_index(kind: PieceKind) -> usize {
    match kind {
        PieceKind::Pawn => 0,
        PieceKind::Knight => 1,
        PieceKind::Bishop => 2,
        PieceKind::Rook => 3,
        PieceKind::Queen => 4,
        PieceKind::King => 5,
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate;
    use crate::board::Position;

    #[test]
    fn starting_position_is_balanced() {
        let position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();

        assert_eq!(evaluate(&position), 0);
    }

    #[test]
    fn score_is_from_the_side_to_move_perspective() {
        let white_to_move = Position::from_fen("7k/8/8/8/8/8/8/Q3K3 w - - 0 1").unwrap();
        let black_to_move = Position::from_fen("7k/8/8/8/8/8/8/Q3K3 b - - 0 1").unwrap();

        assert!(evaluate(&white_to_move) > 0);
        assert!(evaluate(&black_to_move) < 0);
    }
}
