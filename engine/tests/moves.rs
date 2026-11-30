use chess_engine::board::{Color, Move, PieceKind, Position};

const START_POSITION: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[test]
fn double_pawn_push_updates_turn_en_passant_and_clocks() {
    let mut position = Position::from_fen(START_POSITION).expect("start FEN should parse");
    let before = position.clone();

    let white_undo = position
        .make_move(Move::new(12, 28))
        .expect("e2-e4 should be structurally valid");
    assert_eq!(position.side_to_move(), Color::Black);
    assert_eq!(position.en_passant_square(), Some(20));
    assert_eq!(position.halfmove_clock, 0);
    assert_eq!(position.fullmove_number, 1);
    assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());

    let black_undo = position
        .make_move(Move::new(51, 35))
        .expect("d7-d5 should be structurally valid");
    assert_eq!(position.side_to_move(), Color::White);
    assert_eq!(position.en_passant_square(), Some(43));
    assert_eq!(position.fullmove_number, 2);
    assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());

    position.unmake_move(black_undo);
    position.unmake_move(white_undo);
    assert_eq!(position, before);
}

#[test]
fn captures_and_castling_right_changes_unmake_exactly() {
    let fen = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 9 10";
    let mut position = Position::from_fen(fen).expect("valid FEN should parse");
    let before = position.clone();

    let undo = position
        .make_move(Move::new(0, 56))
        .expect("a1xa8 should be structurally valid");
    assert_eq!(position.piece_at(56), Some((Color::White, PieceKind::Rook)));
    assert_eq!(position.piece_at(0), None);
    assert!(!position.castling_rights().black_queen_side);
    assert!(position.castling_rights().black_king_side);
    assert_eq!(position.halfmove_clock, 0);
    assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());

    position.unmake_move(undo);
    assert_eq!(position, before);
}

#[test]
fn en_passant_capture_unmakes_both_pawns() {
    let fen = "4k3/8/8/3pP3/8/8/8/4K3 w - d6 3 2";
    let mut position = Position::from_fen(fen).expect("valid FEN should parse");
    let before = position.clone();

    let undo = position
        .make_move(Move::new(36, 43))
        .expect("e5xd6 en passant should be structurally valid");
    assert_eq!(position.piece_at(35), None);
    assert_eq!(position.piece_at(43), Some((Color::White, PieceKind::Pawn)));
    assert_eq!(position.en_passant_square(), None);
    assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());

    position.unmake_move(undo);
    assert_eq!(position, before);
}

#[test]
fn castling_moves_both_pieces_and_unmakes_exactly() {
    let fen = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 6 14";
    let mut position = Position::from_fen(fen).expect("valid FEN should parse");
    let before = position.clone();

    let undo = position
        .make_move(Move::new(4, 6))
        .expect("e1-g1 castling should be structurally valid");
    assert_eq!(position.piece_at(6), Some((Color::White, PieceKind::King)));
    assert_eq!(position.piece_at(5), Some((Color::White, PieceKind::Rook)));
    assert!(!position.castling_rights().white_king_side);
    assert!(!position.castling_rights().white_queen_side);
    assert_eq!(position.halfmove_clock, 7);
    assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());

    position.unmake_move(undo);
    assert_eq!(position, before);
}

#[test]
fn promotion_replaces_the_pawn_and_unmakes_exactly() {
    let fen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1";
    let mut position = Position::from_fen(fen).expect("valid FEN should parse");
    let before = position.clone();

    let undo = position
        .make_move(Move::new(48, 56).with_promotion(PieceKind::Queen))
        .expect("a7-a8=Q should be structurally valid");
    assert_eq!(position.piece_at(48), None);
    assert_eq!(
        position.piece_at(56),
        Some((Color::White, PieceKind::Queen))
    );
    assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());

    position.unmake_move(undo);
    assert_eq!(position, before);
}

#[test]
fn invalid_move_state_changes_are_rejected_without_mutation() {
    let mut position = Position::from_fen(START_POSITION).expect("start FEN should parse");
    let before = position.clone();

    assert!(position
        .make_move(Move::new(12, 20).with_promotion(PieceKind::Queen))
        .is_err());
    assert!(position.make_move(Move::new(12, 64)).is_err());
    assert_eq!(position, before);
}
