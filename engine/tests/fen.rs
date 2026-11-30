use chess_engine::board::{CastlingRights, Color, PieceKind, Position};

const START_POSITION: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[test]
fn starting_position_parses_and_round_trips() {
    let position = Position::from_fen(START_POSITION).expect("start FEN should parse");

    assert_eq!(position.to_fen(), START_POSITION);
    assert_eq!(position.side_to_move(), Color::White);
    assert_eq!(
        position
            .bitboard(Color::White, PieceKind::Pawn)
            .count_ones(),
        8
    );
    assert_eq!(
        position
            .bitboard(Color::Black, PieceKind::Knight)
            .count_ones(),
        2
    );
}

#[test]
fn parses_en_passant_castling_and_clocks() {
    let fen = "r3k2r/8/8/8/3pP3/8/8/R3K2R b KQkq e3 17 42";
    let position = Position::from_fen(fen).expect("valid FEN should parse");

    assert_eq!(position.to_fen(), fen);
    assert_eq!(position.side_to_move(), Color::Black);
    assert_eq!(position.en_passant_square(), Some(20));
    assert_eq!(position.halfmove_clock, 17);
    assert_eq!(position.fullmove_number, 42);
    let rights = position.castling_rights();
    assert!(rights.white_king_side);
    assert!(rights.white_queen_side);
    assert!(rights.black_king_side);
    assert!(rights.black_queen_side);
}

#[test]
fn empty_board_round_trips() {
    let fen = "8/8/8/8/8/8/8/8 w - - 0 1";
    let position = Position::from_fen(fen).expect("empty board FEN should parse");

    assert_eq!(position.to_fen(), fen);
    assert_eq!(position.occupied(), 0);
}

#[test]
fn rejects_malformed_fen_fields() {
    let invalid_fens = [
        "9/8/8/8/8/8/8/8 w - - 0 1",
        "X7/8/8/8/8/8/8/8 w - - 0 1",
        "8/8/8/8/8/8/8/8 x - - 0 1",
        "8/8/8/8/8/8/8/8 w KK - 0 1",
        "8/8/8/8/8/8/8/8 w - e3 0 1",
        "8/8/8/8/8/8/8/8 b - i3 0 1",
        "8/8/8/8/8/8/8/8 w - - -1 1",
        "8/8/8/8/8/8/8/8 w - - +0 1",
        "8/8/8/8/8/8/8/8 w - - 0 +1",
        "8/8/8/8/8/8/8/8 w - - 0 0",
        "8/8/8/8/8/8/8/8 w - - 0 1 extra",
    ];

    for fen in invalid_fens {
        assert!(
            Position::from_fen(fen).is_err(),
            "expected FEN to be rejected: {fen}"
        );
    }
}

#[test]
fn zobrist_key_is_deterministic_and_updates_incrementally() {
    let mut position = Position::from_fen(START_POSITION).expect("start FEN should parse");
    let initial_key = position.zobrist_key();
    let duplicate = Position::from_fen(START_POSITION).expect("start FEN should parse");
    let other_clocks =
        Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 99 42")
            .expect("valid FEN should parse");

    assert_eq!(initial_key, duplicate.zobrist_key());
    assert_eq!(initial_key, other_clocks.zobrist_key());
    assert_eq!(initial_key, position.recompute_zobrist_key());

    assert_eq!(
        position
            .set_piece_at(8, None)
            .expect("a2 is a valid square"),
        Some((Color::White, PieceKind::Pawn))
    );
    position
        .set_piece_at(16, Some((Color::White, PieceKind::Pawn)))
        .expect("a3 is a valid square");
    assert_ne!(position.zobrist_key(), initial_key);
    assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());

    position
        .set_piece_at(16, None)
        .expect("a3 is a valid square");
    position
        .set_piece_at(8, Some((Color::White, PieceKind::Pawn)))
        .expect("a2 is a valid square");
    assert_eq!(position.zobrist_key(), initial_key);

    let original_rights = position.castling_rights();
    position.set_castling_rights(CastlingRights::default());
    let no_castling_key = position.zobrist_key();
    assert_ne!(no_castling_key, initial_key);
    assert_eq!(no_castling_key, position.recompute_zobrist_key());

    position.set_side_to_move(Color::Black);
    let black_to_move_key = position.zobrist_key();
    assert_ne!(black_to_move_key, no_castling_key);
    assert_eq!(black_to_move_key, position.recompute_zobrist_key());

    position
        .set_en_passant_square(Some(20))
        .expect("e3 is valid when Black is to move");
    assert_ne!(position.zobrist_key(), black_to_move_key);
    assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());
    assert_ne!(position.zobrist_key(), initial_key);

    position
        .set_en_passant_square(None)
        .expect("clearing en passant is valid");
    position.set_side_to_move(Color::White);
    position.set_castling_rights(original_rights);
    assert_eq!(position.zobrist_key(), initial_key);
}

#[test]
fn rejects_invalid_incremental_square_updates() {
    let mut position = Position::from_fen(START_POSITION).expect("start FEN should parse");

    assert!(position
        .set_piece_at(64, Some((Color::White, PieceKind::Pawn)))
        .is_err());
    assert!(position.set_en_passant_square(Some(64)).is_err());
    assert!(position.set_en_passant_square(Some(20)).is_err());
    assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());
}
