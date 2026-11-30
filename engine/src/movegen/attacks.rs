use super::magic;
use crate::board::{Color, PieceKind, Position};

const KNIGHT_OFFSETS: [(i8, i8); 8] = [
    (1, 2),
    (2, 1),
    (2, -1),
    (1, -2),
    (-1, -2),
    (-2, -1),
    (-2, 1),
    (-1, 2),
];
const KING_OFFSETS: [(i8, i8); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

pub fn pawn_attacks(square: u8, color: Color) -> u64 {
    if square >= 64 {
        return 0;
    }

    let file = (square % 8) as i8;
    let rank = (square / 8) as i8;
    let next_rank = rank
        + match color {
            Color::White => 1,
            Color::Black => -1,
        };
    if !(0..8).contains(&next_rank) {
        return 0;
    }

    let mut attacks = 0;
    for next_file in [file - 1, file + 1] {
        if (0..8).contains(&next_file) {
            attacks |= bit(next_rank as u8 * 8 + next_file as u8);
        }
    }
    attacks
}

pub fn knight_attacks(square: u8) -> u64 {
    attacks_from_offsets(square, &KNIGHT_OFFSETS)
}

pub fn king_attacks(square: u8) -> u64 {
    attacks_from_offsets(square, &KING_OFFSETS)
}

pub fn rook_attacks(square: u8, occupancy: u64) -> u64 {
    magic::rook_attacks(square, occupancy)
}

pub fn bishop_attacks(square: u8, occupancy: u64) -> u64 {
    magic::bishop_attacks(square, occupancy)
}

pub fn rook_attacks_ray(square: u8, occupancy: u64) -> u64 {
    magic::rook_attacks_ray(square, occupancy)
}

pub fn bishop_attacks_ray(square: u8, occupancy: u64) -> u64 {
    magic::bishop_attacks_ray(square, occupancy)
}

pub fn queen_attacks(square: u8, occupancy: u64) -> u64 {
    rook_attacks(square, occupancy) | bishop_attacks(square, occupancy)
}

pub fn is_square_attacked(position: &Position, square: u8, by_color: Color) -> bool {
    is_square_attacked_with_occupancy(position, square, by_color, position.occupied())
}

pub fn is_square_attacked_with_occupancy(
    position: &Position,
    square: u8,
    by_color: Color,
    occupancy: u64,
) -> bool {
    if square >= 64 {
        return false;
    }

    let reverse_pawn_color = match by_color {
        Color::White => Color::Black,
        Color::Black => Color::White,
    };
    if pawn_attacks(square, reverse_pawn_color) & position.bitboard(by_color, PieceKind::Pawn) != 0
    {
        return true;
    }
    if knight_attacks(square) & position.bitboard(by_color, PieceKind::Knight) != 0 {
        return true;
    }
    if king_attacks(square) & position.bitboard(by_color, PieceKind::King) != 0 {
        return true;
    }

    let diagonal_attackers = position.bitboard(by_color, PieceKind::Bishop)
        | position.bitboard(by_color, PieceKind::Queen);
    if bishop_attacks(square, occupancy) & diagonal_attackers != 0 {
        return true;
    }

    let straight_attackers = position.bitboard(by_color, PieceKind::Rook)
        | position.bitboard(by_color, PieceKind::Queen);
    rook_attacks(square, occupancy) & straight_attackers != 0
}

fn attacks_from_offsets(square: u8, offsets: &[(i8, i8)]) -> u64 {
    if square >= 64 {
        return 0;
    }

    let file = (square % 8) as i8;
    let rank = (square / 8) as i8;
    offsets
        .iter()
        .fold(0, |attacks, (file_offset, rank_offset)| {
            let next_file = file + file_offset;
            let next_rank = rank + rank_offset;
            if (0..8).contains(&next_file) && (0..8).contains(&next_rank) {
                attacks | bit(next_rank as u8 * 8 + next_file as u8)
            } else {
                attacks
            }
        })
}

const fn bit(square: u8) -> u64 {
    1u64 << square
}
