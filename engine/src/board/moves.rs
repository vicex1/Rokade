use std::{error::Error, fmt};

use super::{zobrist, CastlingRights, Color, PieceKind, Position, PositionError};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    pub promotion: Option<PieceKind>,
}

impl Move {
    pub const fn new(from: u8, to: u8) -> Self {
        Self {
            from,
            to,
            promotion: None,
        }
    }

    pub const fn with_promotion(mut self, promotion: PieceKind) -> Self {
        self.promotion = Some(promotion);
        self
    }
}

#[derive(Debug)]
pub struct Undo {
    mv: Move,
    side_to_move: Color,
    moving_piece: PieceKind,
    captured_piece: Option<(u8, PieceKind)>,
    castling_rights: CastlingRights,
    en_passant: Option<u8>,
    halfmove_clock: u32,
    fullmove_number: u32,
    zobrist_key: u64,
    rook_move: Option<(u8, u8)>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NullUndo {
    side_to_move: Color,
    en_passant: Option<u8>,
    zobrist_key: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoveError {
    InvalidSquares,
    EmptySource,
    WrongSideToMove,
    OwnPieceOnDestination,
    CannotCaptureKing,
    InvalidPromotion,
    InvalidEnPassant,
    InvalidCastling,
    InvalidDoublePawnPush,
    ClockOverflow,
    Position(PositionError),
}

impl Position {
    pub(crate) fn make_null_move(&mut self) -> NullUndo {
        let undo = NullUndo {
            side_to_move: self.side_to_move,
            en_passant: self.en_passant,
            zobrist_key: self.zobrist_key,
        };

        if let Some(square) = self.en_passant.take() {
            self.zobrist_key ^= zobrist::en_passant_key(square % 8);
        }
        self.side_to_move = self.side_to_move.opposite();
        self.zobrist_key ^= zobrist::side_to_move_key();

        undo
    }

    pub(crate) fn unmake_null_move(&mut self, undo: NullUndo) {
        self.side_to_move = undo.side_to_move;
        self.en_passant = undo.en_passant;
        self.zobrist_key = undo.zobrist_key;
    }

    /// Applies a structurally valid move. Geometry and king safety are
    /// the move generator's responsibility.
    pub fn make_move(&mut self, mv: Move) -> Result<Undo, MoveError> {
        if mv.from >= 64 || mv.to >= 64 || mv.from == mv.to {
            return Err(MoveError::InvalidSquares);
        }

        let side_to_move = self.side_to_move;
        let (moving_color, moving_piece) = self.piece_at(mv.from).ok_or(MoveError::EmptySource)?;
        if moving_color != side_to_move {
            return Err(MoveError::WrongSideToMove);
        }

        let destination_piece = self.piece_at(mv.to);
        if let Some((destination_color, destination_kind)) = destination_piece {
            if destination_color == moving_color {
                return Err(MoveError::OwnPieceOnDestination);
            }
            if destination_kind == PieceKind::King {
                return Err(MoveError::CannotCaptureKing);
            }
        }

        let en_passant_capture = moving_piece == PieceKind::Pawn
            && self.en_passant == Some(mv.to)
            && destination_piece.is_none();
        let captured_square = if en_passant_capture {
            let square = match moving_color {
                Color::White => mv.to.checked_sub(8),
                Color::Black => mv.to.checked_add(8).filter(|square| *square < 64),
            }
            .ok_or(MoveError::InvalidEnPassant)?;
            if self.piece_at(square) != Some((moving_color.opposite(), PieceKind::Pawn)) {
                return Err(MoveError::InvalidEnPassant);
            }
            Some(square)
        } else {
            destination_piece.map(|_| mv.to)
        };
        let captured_piece = captured_square
            .and_then(|square| self.piece_at(square).map(|(_, kind)| (square, kind)));

        let promotion_rank = match moving_color {
            Color::White => 7,
            Color::Black => 0,
        };
        if moving_piece == PieceKind::Pawn {
            match (mv.promotion, mv.to / 8 == promotion_rank) {
                (
                    Some(
                        PieceKind::Knight | PieceKind::Bishop | PieceKind::Rook | PieceKind::Queen,
                    ),
                    true,
                ) => {}
                (None, false) => {}
                _ => return Err(MoveError::InvalidPromotion),
            }
        } else if mv.promotion.is_some() {
            return Err(MoveError::InvalidPromotion);
        }

        let double_pawn_push = moving_piece == PieceKind::Pawn
            && match moving_color {
                Color::White => mv.from / 8 == 1 && mv.to == mv.from + 16,
                Color::Black => mv.from / 8 == 6 && mv.from == mv.to + 16,
            };
        if moving_piece == PieceKind::Pawn && mv.from.abs_diff(mv.to) == 16 && !double_pawn_push {
            return Err(MoveError::InvalidDoublePawnPush);
        }

        let rook_move = self.castling_rook_move(mv, moving_color, moving_piece)?;
        let next_halfmove_clock = if moving_piece == PieceKind::Pawn || captured_piece.is_some() {
            0
        } else {
            self.halfmove_clock
                .checked_add(1)
                .ok_or(MoveError::ClockOverflow)?
        };
        let next_fullmove_number = if moving_color == Color::Black {
            self.fullmove_number
                .checked_add(1)
                .ok_or(MoveError::ClockOverflow)?
        } else {
            self.fullmove_number
        };

        let undo = Undo {
            mv,
            side_to_move,
            moving_piece,
            captured_piece,
            castling_rights: self.castling_rights,
            en_passant: self.en_passant,
            halfmove_clock: self.halfmove_clock,
            fullmove_number: self.fullmove_number,
            zobrist_key: self.zobrist_key,
            rook_move,
        };

        self.set_en_passant_square(None)?;
        self.set_piece_at(mv.from, None)?;
        if en_passant_capture {
            self.set_piece_at(
                captured_square.expect("en passant has a captured square"),
                None,
            )?;
        }
        self.set_piece_at(
            mv.to,
            Some((moving_color, mv.promotion.unwrap_or(moving_piece))),
        )?;

        if let Some((rook_from, rook_to)) = rook_move {
            self.set_piece_at(rook_from, None)?;
            self.set_piece_at(rook_to, Some((moving_color, PieceKind::Rook)))?;
        }

        let mut castling_rights = self.castling_rights;
        update_castling_rights(
            &mut castling_rights,
            moving_color,
            moving_piece,
            mv.from,
            captured_piece,
        );
        self.set_castling_rights(castling_rights);
        self.halfmove_clock = next_halfmove_clock;
        self.fullmove_number = next_fullmove_number;
        self.set_side_to_move(moving_color.opposite());

        if double_pawn_push {
            self.set_en_passant_square(Some((mv.from + mv.to) / 2))?;
        }

        Ok(undo)
    }

    pub fn unmake_move(&mut self, undo: Undo) {
        let mv = undo.mv;
        self.set_piece_at(mv.to, None)
            .expect("undo move destination must be a board square");
        if let Some((rook_from, rook_to)) = undo.rook_move {
            self.set_piece_at(rook_to, None)
                .expect("undo rook destination must be a board square");
            self.set_piece_at(rook_from, Some((undo.side_to_move, PieceKind::Rook)))
                .expect("undo rook source must be a board square");
        }
        self.set_piece_at(mv.from, Some((undo.side_to_move, undo.moving_piece)))
            .expect("undo move source must be a board square");
        if let Some((square, kind)) = undo.captured_piece {
            self.set_piece_at(square, Some((undo.side_to_move.opposite(), kind)))
                .expect("undo capture square must be a board square");
        }

        self.side_to_move = undo.side_to_move;
        self.castling_rights = undo.castling_rights;
        self.en_passant = undo.en_passant;
        self.halfmove_clock = undo.halfmove_clock;
        self.fullmove_number = undo.fullmove_number;
        self.zobrist_key = undo.zobrist_key;
    }

    fn castling_rook_move(
        &self,
        mv: Move,
        color: Color,
        piece: PieceKind,
    ) -> Result<Option<(u8, u8)>, MoveError> {
        let home_square = match color {
            Color::White => 4,
            Color::Black => 60,
        };
        if piece != PieceKind::King || mv.from != home_square {
            return Ok(None);
        }

        let (rook_from, rook_to, allowed, empty_squares): (u8, u8, bool, &[u8]) =
            match (color, mv.to) {
                (Color::White, 6) => (7, 5, self.castling_rights.white_king_side, &[5, 6]),
                (Color::White, 2) => (0, 3, self.castling_rights.white_queen_side, &[1, 2, 3]),
                (Color::Black, 62) => (63, 61, self.castling_rights.black_king_side, &[61, 62]),
                (Color::Black, 58) => {
                    (56, 59, self.castling_rights.black_queen_side, &[57, 58, 59])
                }
                _ => return Ok(None),
            };

        if !allowed
            || self.piece_at(rook_from) != Some((color, PieceKind::Rook))
            || empty_squares
                .iter()
                .any(|square| self.piece_at(*square).is_some())
        {
            return Err(MoveError::InvalidCastling);
        }

        Ok(Some((rook_from, rook_to)))
    }
}

fn update_castling_rights(
    rights: &mut CastlingRights,
    moving_color: Color,
    moving_piece: PieceKind,
    from: u8,
    captured_piece: Option<(u8, PieceKind)>,
) {
    if moving_piece == PieceKind::King {
        match moving_color {
            Color::White => {
                rights.white_king_side = false;
                rights.white_queen_side = false;
            }
            Color::Black => {
                rights.black_king_side = false;
                rights.black_queen_side = false;
            }
        }
    } else if moving_piece == PieceKind::Rook {
        clear_rook_right(rights, moving_color, from);
    }

    if let Some((square, PieceKind::Rook)) = captured_piece {
        clear_rook_right(rights, moving_color.opposite(), square);
    }
}

fn clear_rook_right(rights: &mut CastlingRights, color: Color, square: u8) {
    match (color, square) {
        (Color::White, 0) => rights.white_queen_side = false,
        (Color::White, 7) => rights.white_king_side = false,
        (Color::Black, 56) => rights.black_queen_side = false,
        (Color::Black, 63) => rights.black_king_side = false,
        _ => {}
    }
}

impl From<PositionError> for MoveError {
    fn from(error: PositionError) -> Self {
        Self::Position(error)
    }
}

impl fmt::Display for MoveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidSquares => "move squares must be distinct board squares",
            Self::EmptySource => "move source square is empty",
            Self::WrongSideToMove => "move piece does not belong to the side to move",
            Self::OwnPieceOnDestination => "move destination contains a friendly piece",
            Self::CannotCaptureKing => "a king cannot be captured",
            Self::InvalidPromotion => "invalid pawn promotion",
            Self::InvalidEnPassant => "invalid en passant capture",
            Self::InvalidCastling => "invalid castling move",
            Self::InvalidDoublePawnPush => "invalid double pawn push",
            Self::ClockOverflow => "move clock overflow",
            Self::Position(error) => return write!(formatter, "{error}"),
        };
        formatter.write_str(message)
    }
}

impl Error for MoveError {}
