use std::{error::Error, fmt};

use crate::board::{Color, Move, MoveError, PieceKind, Position};

use super::attacks::{
    bishop_attacks, is_square_attacked, is_square_attacked_with_occupancy, king_attacks,
    knight_attacks, queen_attacks, rook_attacks,
};

const PROMOTIONS: [PieceKind; 4] = [
    PieceKind::Queen,
    PieceKind::Rook,
    PieceKind::Bishop,
    PieceKind::Knight,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoveGenError {
    MissingKing(Color),
    InvalidMove(MoveError),
    NodeCountOverflow,
}

impl fmt::Display for MoveGenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKing(color) => write!(formatter, "{color:?} must have exactly one king"),
            Self::InvalidMove(error) => write!(formatter, "generated invalid move: {error}"),
            Self::NodeCountOverflow => formatter.write_str("perft node count overflowed u64"),
        }
    }
}

impl Error for MoveGenError {}

impl From<MoveError> for MoveGenError {
    fn from(error: MoveError) -> Self {
        Self::InvalidMove(error)
    }
}

pub fn generate_pseudo_legal_moves(position: &Position) -> Vec<Move> {
    let side = position.side_to_move();
    let opponent = side.opposite();
    let friendly = position.occupied_by(side);
    let enemy = position.occupied_by(opponent);
    let enemy_king = position.bitboard(opponent, PieceKind::King);
    let occupancy = friendly | enemy;
    let mut moves = Vec::new();

    generate_pawn_moves(position, side, enemy, enemy_king, occupancy, &mut moves);

    for kind in [
        PieceKind::Knight,
        PieceKind::Bishop,
        PieceKind::Rook,
        PieceKind::Queen,
        PieceKind::King,
    ] {
        let mut pieces = position.bitboard(side, kind);
        while pieces != 0 {
            let from = pieces.trailing_zeros() as u8;
            pieces &= pieces - 1;
            let targets = match kind {
                PieceKind::Knight => knight_attacks(from),
                PieceKind::Bishop => bishop_attacks(from, occupancy),
                PieceKind::Rook => rook_attacks(from, occupancy),
                PieceKind::Queen => queen_attacks(from, occupancy),
                PieceKind::King => king_attacks(from),
                PieceKind::Pawn => unreachable!(),
            } & !friendly
                & !enemy_king;
            add_targets(&mut moves, from, targets);
        }
    }

    add_castling_moves(position, &mut moves);
    moves
}

pub fn generate_legal_moves(position: &mut Position) -> Result<Vec<Move>, MoveGenError> {
    let side = validate_kings(position)?;

    let mut moves = generate_pseudo_legal_moves(position);
    let mut legal_count = 0;
    for candidate_index in 0..moves.len() {
        let mv = moves[candidate_index];
        if candidate_is_legal(position, side, mv)? {
            moves[legal_count] = mv;
            legal_count += 1;
        }
    }

    moves.truncate(legal_count);
    Ok(moves)
}

pub(crate) fn generate_legal_tactical_moves(
    position: &mut Position,
) -> Result<(Vec<Move>, bool), MoveGenError> {
    let side = validate_kings(position)?;
    let mut moves = generate_pseudo_legal_moves(position);
    let mut legal_count = 0;
    let mut has_legal_move = false;

    for candidate_index in 0..moves.len() {
        let mv = moves[candidate_index];
        let tactical = mv.promotion.is_some()
            || position
                .piece_at(mv.to)
                .is_some_and(|(color, _)| color != side)
            || (position.en_passant_square() == Some(mv.to)
                && position
                    .piece_at(mv.from)
                    .is_some_and(|(_, kind)| kind == PieceKind::Pawn));
        if !tactical && has_legal_move {
            continue;
        }

        if candidate_is_legal(position, side, mv)? {
            has_legal_move = true;
            if tactical {
                moves[legal_count] = mv;
                legal_count += 1;
            }
        }
    }

    moves.truncate(legal_count);
    Ok((moves, has_legal_move))
}

fn validate_kings(position: &Position) -> Result<Color, MoveGenError> {
    let side = position.side_to_move();
    if position.king_square(side).is_none() {
        return Err(MoveGenError::MissingKing(side));
    }
    if position.king_square(side.opposite()).is_none() {
        return Err(MoveGenError::MissingKing(side.opposite()));
    }
    Ok(side)
}

fn candidate_is_legal(
    position: &mut Position,
    side: Color,
    mv: Move,
) -> Result<bool, MoveGenError> {
    let undo = position.make_move(mv)?;
    let king_square = position.king_square(side);
    let leaves_king_in_check = king_square
        .map(|square| is_square_attacked(position, square, side.opposite()))
        .unwrap_or(true);
    position.unmake_move(undo);

    if king_square.is_none() {
        return Err(MoveGenError::MissingKing(side));
    }
    Ok(!leaves_king_in_check)
}

pub fn perft(position: &mut Position, depth: u8) -> Result<u64, MoveGenError> {
    if depth == 0 {
        return Ok(1);
    }

    let moves = generate_legal_moves(position)?;
    let mut nodes = 0u64;
    for mv in moves {
        let undo = position.make_move(mv)?;
        let child_nodes = perft(position, depth - 1);
        position.unmake_move(undo);
        nodes = nodes
            .checked_add(child_nodes?)
            .ok_or(MoveGenError::NodeCountOverflow)?;
    }
    Ok(nodes)
}

pub fn perft_divide(position: &mut Position, depth: u8) -> Result<Vec<(Move, u64)>, MoveGenError> {
    if depth == 0 {
        return Ok(Vec::new());
    }

    let moves = generate_legal_moves(position)?;
    let mut divide = Vec::with_capacity(moves.len());
    for mv in moves {
        let undo = position.make_move(mv)?;
        let child_nodes = perft(position, depth - 1);
        position.unmake_move(undo);
        divide.push((mv, child_nodes?));
    }
    Ok(divide)
}

fn generate_pawn_moves(
    position: &Position,
    side: Color,
    enemy: u64,
    enemy_king: u64,
    occupancy: u64,
    moves: &mut Vec<Move>,
) {
    let forward: i16 = match side {
        Color::White => 8,
        Color::Black => -8,
    };
    let starting_rank = match side {
        Color::White => 1,
        Color::Black => 6,
    };
    let mut pawns = position.bitboard(side, PieceKind::Pawn);

    while pawns != 0 {
        let from = pawns.trailing_zeros() as u8;
        pawns &= pawns - 1;
        let file = (from % 8) as i8;
        let rank = (from / 8) as i8;
        let one_step = from as i16 + forward;

        if (0..64).contains(&one_step) && occupancy & bit(one_step as u8) == 0 {
            add_pawn_move(moves, from, one_step as u8, side);

            let two_step = from as i16 + forward * 2;
            if rank == starting_rank
                && (0..64).contains(&two_step)
                && occupancy & bit(two_step as u8) == 0
            {
                moves.push(Move::new(from, two_step as u8));
            }
        }

        let next_rank = rank + if side == Color::White { 1 } else { -1 };
        if !(0..8).contains(&next_rank) {
            continue;
        }

        for next_file in [file - 1, file + 1] {
            if !(0..8).contains(&next_file) {
                continue;
            }
            let to = next_rank as u8 * 8 + next_file as u8;
            let target = bit(to);
            if enemy & target != 0 && enemy_king & target == 0 {
                add_pawn_move(moves, from, to, side);
            } else if position.en_passant_square() == Some(to)
                && occupancy & target == 0
                && en_passant_pawn_square(to, side).is_some_and(|square| {
                    position.piece_at(square) == Some((side.opposite(), PieceKind::Pawn))
                })
            {
                moves.push(Move::new(from, to));
            }
        }
    }
}

fn add_pawn_move(moves: &mut Vec<Move>, from: u8, to: u8, side: Color) {
    let promotion_rank = match side {
        Color::White => 7,
        Color::Black => 0,
    };
    if to / 8 == promotion_rank {
        for promotion in PROMOTIONS {
            moves.push(Move::new(from, to).with_promotion(promotion));
        }
    } else {
        moves.push(Move::new(from, to));
    }
}

fn add_targets(moves: &mut Vec<Move>, from: u8, mut targets: u64) {
    while targets != 0 {
        let to = targets.trailing_zeros() as u8;
        targets &= targets - 1;
        moves.push(Move::new(from, to));
    }
}

fn add_castling_moves(position: &Position, moves: &mut Vec<Move>) {
    let side = position.side_to_move();
    let opponent = side.opposite();
    let (king_from, rook_king_from, rook_queen_from, king_target_king, king_target_queen) =
        match side {
            Color::White => (4, 7, 0, 6, 2),
            Color::Black => (60, 63, 56, 62, 58),
        };
    if position.piece_at(king_from) != Some((side, PieceKind::King))
        || is_square_attacked(position, king_from, opponent)
    {
        return;
    }

    let occupancy_without_king = position.occupied() & !bit(king_from);
    let rights = position.castling_rights();
    let (king_side, queen_side) = match side {
        Color::White => (rights.white_king_side, rights.white_queen_side),
        Color::Black => (rights.black_king_side, rights.black_queen_side),
    };

    if king_side
        && position.piece_at(rook_king_from) == Some((side, PieceKind::Rook))
        && position.piece_at(king_from + 1).is_none()
        && position.piece_at(king_from + 2).is_none()
        && !is_square_attacked_with_occupancy(
            position,
            king_from + 1,
            opponent,
            occupancy_without_king,
        )
        && !is_square_attacked_with_occupancy(
            position,
            king_target_king,
            opponent,
            occupancy_without_king,
        )
    {
        moves.push(Move::new(king_from, king_target_king));
    }

    if queen_side
        && position.piece_at(rook_queen_from) == Some((side, PieceKind::Rook))
        && position.piece_at(king_from - 1).is_none()
        && position.piece_at(king_from - 2).is_none()
        && position.piece_at(king_from - 3).is_none()
        && !is_square_attacked_with_occupancy(
            position,
            king_from - 1,
            opponent,
            occupancy_without_king,
        )
        && !is_square_attacked_with_occupancy(
            position,
            king_target_queen,
            opponent,
            occupancy_without_king,
        )
    {
        moves.push(Move::new(king_from, king_target_queen));
    }
}

fn en_passant_pawn_square(target: u8, side: Color) -> Option<u8> {
    match side {
        Color::White => target.checked_sub(8),
        Color::Black => target.checked_add(8).filter(|square| *square < 64),
    }
}

const fn bit(square: u8) -> u64 {
    1u64 << square
}

#[cfg(test)]
mod tests {
    use super::generate_legal_tactical_moves;
    use crate::board::{Move, PieceKind, Position};

    #[test]
    fn tactical_moves_include_en_passant_and_quiet_promotions() {
        let mut en_passant =
            Position::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").expect("valid FEN");
        let (moves, has_legal_move) =
            generate_legal_tactical_moves(&mut en_passant).expect("both kings exist");
        assert!(has_legal_move);
        assert!(moves.contains(&Move::new(36, 43)));

        let mut promotion =
            Position::from_fen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1").expect("valid FEN");
        let (moves, has_legal_move) =
            generate_legal_tactical_moves(&mut promotion).expect("both kings exist");
        assert!(has_legal_move);
        assert_eq!(
            moves
                .iter()
                .filter(|mv| mv.from == 48 && mv.to == 56 && mv.promotion.is_some())
                .count(),
            4
        );
        assert!(moves.iter().all(|mv| mv.promotion.is_some()));
        assert!(moves
            .iter()
            .any(|mv| mv.promotion == Some(PieceKind::Queen)));

        let mut knight =
            Position::from_fen("4k3/8/8/1N1p4/8/8/8/4K3 w - d6 0 1").expect("valid FEN");
        let (moves, has_legal_move) =
            generate_legal_tactical_moves(&mut knight).expect("both kings exist");
        assert!(has_legal_move);
        assert!(!moves.contains(&Move::new(33, 43)));
    }

    #[test]
    fn tactical_move_generation_distinguishes_quiet_positions_from_stalemate() {
        let mut quiet =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
                .expect("valid FEN");
        let (moves, has_legal_move) =
            generate_legal_tactical_moves(&mut quiet).expect("both kings exist");
        assert!(moves.is_empty());
        assert!(has_legal_move);

        let mut stalemate =
            Position::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").expect("valid FEN");
        let (moves, has_legal_move) =
            generate_legal_tactical_moves(&mut stalemate).expect("both kings exist");
        assert!(moves.is_empty());
        assert!(!has_legal_move);
    }
}
