use std::{error::Error, fmt};

mod moves;
mod zobrist;

pub use moves::{Move, MoveError, Undo};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Color {
    White,
    Black,
}

impl Color {
    fn index(self) -> usize {
        match self {
            Self::White => 0,
            Self::Black => 1,
        }
    }

    fn fen_char(self) -> char {
        match self {
            Self::White => 'w',
            Self::Black => 'b',
        }
    }

    pub const fn opposite(self) -> Self {
        match self {
            Self::White => Self::Black,
            Self::Black => Self::White,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PieceKind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl PieceKind {
    const ALL: [Self; 6] = [
        Self::Pawn,
        Self::Knight,
        Self::Bishop,
        Self::Rook,
        Self::Queen,
        Self::King,
    ];

    fn index(self) -> usize {
        match self {
            Self::Pawn => 0,
            Self::Knight => 1,
            Self::Bishop => 2,
            Self::Rook => 3,
            Self::Queen => 4,
            Self::King => 5,
        }
    }

    fn from_fen_char(character: char) -> Option<(Color, Self)> {
        let color = if character.is_ascii_uppercase() {
            Color::White
        } else if character.is_ascii_lowercase() {
            Color::Black
        } else {
            return None;
        };

        let kind = match character.to_ascii_lowercase() {
            'p' => Self::Pawn,
            'n' => Self::Knight,
            'b' => Self::Bishop,
            'r' => Self::Rook,
            'q' => Self::Queen,
            'k' => Self::King,
            _ => return None,
        };

        Some((color, kind))
    }

    fn fen_char(self, color: Color) -> char {
        let character = match self {
            Self::Pawn => 'p',
            Self::Knight => 'n',
            Self::Bishop => 'b',
            Self::Rook => 'r',
            Self::Queen => 'q',
            Self::King => 'k',
        };

        match color {
            Color::White => character.to_ascii_uppercase(),
            Color::Black => character,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CastlingRights {
    pub white_king_side: bool,
    pub white_queen_side: bool,
    pub black_king_side: bool,
    pub black_queen_side: bool,
}

impl CastlingRights {
    fn from_fen(field: &str) -> Result<Self, FenError> {
        if field == "-" {
            return Ok(Self::default());
        }

        let mut rights = Self::default();
        for character in field.chars() {
            let right = match character {
                'K' => &mut rights.white_king_side,
                'Q' => &mut rights.white_queen_side,
                'k' => &mut rights.black_king_side,
                'q' => &mut rights.black_queen_side,
                _ => return Err(FenError::InvalidCastlingRights),
            };

            if *right {
                return Err(FenError::InvalidCastlingRights);
            }
            *right = true;
        }

        Ok(rights)
    }

    fn to_fen(self) -> String {
        let mut field = String::new();
        if self.white_king_side {
            field.push('K');
        }
        if self.white_queen_side {
            field.push('Q');
        }
        if self.black_king_side {
            field.push('k');
        }
        if self.black_queen_side {
            field.push('q');
        }

        if field.is_empty() {
            "-".to_owned()
        } else {
            field
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Position {
    pieces: [[u64; 6]; 2],
    side_to_move: Color,
    castling_rights: CastlingRights,
    en_passant: Option<u8>,
    pub halfmove_clock: u32,
    pub fullmove_number: u32,
    zobrist_key: u64,
}

impl Position {
    pub fn from_fen(fen: &str) -> Result<Self, FenError> {
        let fields: Vec<&str> = fen.split_whitespace().collect();
        if fields.len() != 6 {
            return Err(FenError::FieldCount);
        }

        let mut position = Self {
            pieces: [[0; 6]; 2],
            side_to_move: match fields[1] {
                "w" => Color::White,
                "b" => Color::Black,
                _ => return Err(FenError::InvalidSideToMove),
            },
            castling_rights: CastlingRights::from_fen(fields[2])?,
            en_passant: None,
            halfmove_clock: parse_decimal(fields[4]).ok_or(FenError::InvalidHalfmoveClock)?,
            fullmove_number: parse_decimal(fields[5])
                .filter(|number| *number > 0)
                .ok_or(FenError::InvalidFullmoveNumber)?,
            zobrist_key: 0,
        };

        let ranks: Vec<&str> = fields[0].split('/').collect();
        if ranks.len() != 8 {
            return Err(FenError::InvalidPiecePlacement);
        }

        for (fen_rank, rank_text) in ranks.iter().enumerate() {
            let rank = 7 - fen_rank;
            let mut file = 0usize;

            for character in rank_text.chars() {
                if let Some(empty_squares) = character.to_digit(10) {
                    if !(1..=8).contains(&empty_squares) || file + empty_squares as usize > 8 {
                        return Err(FenError::InvalidPiecePlacement);
                    }
                    file += empty_squares as usize;
                    continue;
                }

                let (color, kind) =
                    PieceKind::from_fen_char(character).ok_or(FenError::InvalidPiecePlacement)?;
                if file >= 8 {
                    return Err(FenError::InvalidPiecePlacement);
                }
                let square = rank * 8 + file;
                position.pieces[color.index()][kind.index()] |= 1u64 << square;
                file += 1;
            }

            if file != 8 {
                return Err(FenError::InvalidPiecePlacement);
            }
        }

        if fields[3] != "-" {
            let square = parse_square(fields[3]).ok_or(FenError::InvalidEnPassantSquare)?;
            let rank = square / 8;
            let expected_rank = match position.side_to_move {
                Color::White => 5,
                Color::Black => 2,
            };
            if rank != expected_rank {
                return Err(FenError::InvalidEnPassantSquare);
            }
            position.en_passant = Some(square);
        }

        position.zobrist_key = position.recompute_zobrist_key();
        Ok(position)
    }

    pub fn to_fen(&self) -> String {
        let mut placement = String::new();

        for rank in (0..8).rev() {
            if rank != 7 {
                placement.push('/');
            }

            let mut empty_squares = 0;
            for file in 0..8 {
                let square = rank * 8 + file;
                if let Some((color, kind)) = self.piece_at(square as u8) {
                    if empty_squares > 0 {
                        placement.push(char::from_digit(empty_squares, 10).unwrap());
                        empty_squares = 0;
                    }
                    placement.push(kind.fen_char(color));
                } else {
                    empty_squares += 1;
                }
            }

            if empty_squares > 0 {
                placement.push(char::from_digit(empty_squares, 10).unwrap());
            }
        }

        let en_passant = self
            .en_passant
            .map(square_to_fen)
            .unwrap_or_else(|| "-".to_owned());

        format!(
            "{} {} {} {} {} {}",
            placement,
            self.side_to_move.fen_char(),
            self.castling_rights.to_fen(),
            en_passant,
            self.halfmove_clock,
            self.fullmove_number
        )
    }

    pub fn bitboard(&self, color: Color, kind: PieceKind) -> u64 {
        self.pieces[color.index()][kind.index()]
    }

    pub fn king_square(&self, color: Color) -> Option<u8> {
        let kings = self.bitboard(color, PieceKind::King);
        (kings.count_ones() == 1).then_some(kings.trailing_zeros() as u8)
    }

    pub fn side_to_move(&self) -> Color {
        self.side_to_move
    }

    pub fn castling_rights(&self) -> CastlingRights {
        self.castling_rights
    }

    pub fn en_passant_square(&self) -> Option<u8> {
        self.en_passant
    }

    pub fn zobrist_key(&self) -> u64 {
        self.zobrist_key
    }

    pub(crate) fn zobrist_key_without_en_passant(&self) -> u64 {
        self.en_passant.map_or(self.zobrist_key, |square| {
            self.zobrist_key ^ zobrist::en_passant_key(square % 8)
        })
    }

    pub fn recompute_zobrist_key(&self) -> u64 {
        let mut key = 0;
        for color in [Color::White, Color::Black] {
            for kind in PieceKind::ALL {
                let mut pieces = self.bitboard(color, kind);
                while pieces != 0 {
                    let square = pieces.trailing_zeros() as u8;
                    key ^= zobrist::piece_key(color, kind, square);
                    pieces &= pieces - 1;
                }
            }
        }

        if self.side_to_move == Color::Black {
            key ^= zobrist::side_to_move_key();
        }
        for (index, enabled) in [
            self.castling_rights.white_king_side,
            self.castling_rights.white_queen_side,
            self.castling_rights.black_king_side,
            self.castling_rights.black_queen_side,
        ]
        .into_iter()
        .enumerate()
        {
            if enabled {
                key ^= zobrist::castling_key(index);
            }
        }
        if let Some(square) = self.en_passant {
            key ^= zobrist::en_passant_key(square % 8);
        }

        key
    }

    pub fn set_piece_at(
        &mut self,
        square: u8,
        piece: Option<(Color, PieceKind)>,
    ) -> Result<Option<(Color, PieceKind)>, PositionError> {
        if square >= 64 {
            return Err(PositionError::InvalidSquare);
        }

        let previous = self.piece_at(square);
        if previous == piece {
            return Ok(previous);
        }

        let mask = 1u64 << square;
        if let Some((color, kind)) = previous {
            self.pieces[color.index()][kind.index()] &= !mask;
            self.zobrist_key ^= zobrist::piece_key(color, kind, square);
        }
        if let Some((color, kind)) = piece {
            self.pieces[color.index()][kind.index()] |= mask;
            self.zobrist_key ^= zobrist::piece_key(color, kind, square);
        }

        Ok(previous)
    }

    pub fn set_side_to_move(&mut self, side_to_move: Color) {
        if self.side_to_move != side_to_move {
            self.zobrist_key ^= zobrist::side_to_move_key();
            self.side_to_move = side_to_move;
        }
    }

    pub fn set_castling_rights(&mut self, castling_rights: CastlingRights) {
        let previous = [
            self.castling_rights.white_king_side,
            self.castling_rights.white_queen_side,
            self.castling_rights.black_king_side,
            self.castling_rights.black_queen_side,
        ];
        let next = [
            castling_rights.white_king_side,
            castling_rights.white_queen_side,
            castling_rights.black_king_side,
            castling_rights.black_queen_side,
        ];

        for (index, (previous, next)) in previous.into_iter().zip(next).enumerate() {
            if previous != next {
                self.zobrist_key ^= zobrist::castling_key(index);
            }
        }
        self.castling_rights = castling_rights;
    }

    pub fn set_en_passant_square(&mut self, square: Option<u8>) -> Result<(), PositionError> {
        if let Some(square) = square {
            if square >= 64 {
                return Err(PositionError::InvalidSquare);
            }
            let expected_rank = match self.side_to_move {
                Color::White => 5,
                Color::Black => 2,
            };
            if square / 8 != expected_rank {
                return Err(PositionError::InvalidEnPassantSquare);
            }
        }

        if self.en_passant == square {
            return Ok(());
        }
        if let Some(previous) = self.en_passant {
            self.zobrist_key ^= zobrist::en_passant_key(previous % 8);
        }
        if let Some(square) = square {
            self.zobrist_key ^= zobrist::en_passant_key(square % 8);
        }
        self.en_passant = square;
        Ok(())
    }

    pub fn piece_at(&self, square: u8) -> Option<(Color, PieceKind)> {
        if square >= 64 {
            return None;
        }

        let mask = 1u64 << square;
        for color in [Color::White, Color::Black] {
            for kind in PieceKind::ALL {
                if self.bitboard(color, kind) & mask != 0 {
                    return Some((color, kind));
                }
            }
        }
        None
    }

    pub fn occupied(&self) -> u64 {
        self.pieces
            .iter()
            .flat_map(|pieces| pieces.iter())
            .fold(0, |occupied, bitboard| occupied | bitboard)
    }

    pub fn occupied_by(&self, color: Color) -> u64 {
        self.pieces[color.index()]
            .iter()
            .fold(0, |occupied, bitboard| occupied | bitboard)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FenError {
    FieldCount,
    InvalidPiecePlacement,
    InvalidSideToMove,
    InvalidCastlingRights,
    InvalidEnPassantSquare,
    InvalidHalfmoveClock,
    InvalidFullmoveNumber,
}

impl fmt::Display for FenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::FieldCount => "FEN must contain six fields",
            Self::InvalidPiecePlacement => "invalid FEN piece placement",
            Self::InvalidSideToMove => "invalid FEN side to move",
            Self::InvalidCastlingRights => "invalid FEN castling rights",
            Self::InvalidEnPassantSquare => "invalid FEN en passant square",
            Self::InvalidHalfmoveClock => "invalid FEN halfmove clock",
            Self::InvalidFullmoveNumber => "invalid FEN fullmove number",
        };
        formatter.write_str(message)
    }
}

impl Error for FenError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PositionError {
    InvalidSquare,
    InvalidEnPassantSquare,
}

impl fmt::Display for PositionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidSquare => "square index must be less than 64",
            Self::InvalidEnPassantSquare => "en passant square does not match the side to move",
        };
        formatter.write_str(message)
    }
}

impl Error for PositionError {}

fn parse_square(square: &str) -> Option<u8> {
    let bytes = square.as_bytes();
    if bytes.len() != 2 || !(b'a'..=b'h').contains(&bytes[0]) || !(b'1'..=b'8').contains(&bytes[1])
    {
        return None;
    }

    Some((bytes[1] - b'1') * 8 + (bytes[0] - b'a'))
}

fn parse_decimal(field: &str) -> Option<u32> {
    if field.is_empty() || !field.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    field.parse().ok()
}

fn square_to_fen(square: u8) -> String {
    let file = char::from(b'a' + square % 8);
    let rank = char::from(b'1' + square / 8);
    format!("{file}{rank}")
}
