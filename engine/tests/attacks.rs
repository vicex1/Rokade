use chess_engine::{
    board::{Color, Position},
    movegen::attacks::{
        bishop_attacks, is_square_attacked, king_attacks, knight_attacks, pawn_attacks,
        queen_attacks, rook_attacks,
    },
};

const fn bit(square: u8) -> u64 {
    1u64 << square
}

#[test]
fn leaper_attacks_respect_board_edges() {
    assert_eq!(knight_attacks(0), bit(10) | bit(17));
    assert_eq!(king_attacks(0), bit(1) | bit(8) | bit(9));
    assert_eq!(pawn_attacks(28, Color::White), bit(35) | bit(37));
    assert_eq!(pawn_attacks(28, Color::Black), bit(19) | bit(21));
    assert_eq!(knight_attacks(64), 0);
    assert_eq!(king_attacks(64), 0);
    assert_eq!(pawn_attacks(64, Color::White), 0);
}

#[test]
fn sliding_attacks_include_the_first_blocker_only() {
    let square = 27;
    let rook_blockers = bit(25) | bit(43);
    let rook = rook_attacks(square, rook_blockers);

    assert_eq!(rook_attacks(square, 0).count_ones(), 14);
    assert!(rook & bit(25) != 0);
    assert!(rook & bit(24) == 0);
    assert!(rook & bit(43) != 0);
    assert!(rook & bit(51) == 0);

    let bishop = bishop_attacks(square, bit(36));
    assert!(bishop & bit(36) != 0);
    assert!(bishop & bit(45) == 0);
    assert_eq!(queen_attacks(64, 0), 0);
}

#[test]
fn square_attack_detection_observes_sliding_blockers() {
    let clear_file =
        Position::from_fen("4k3/8/8/8/8/8/8/4R2K w - - 0 1").expect("valid FEN should parse");
    let blocked_file =
        Position::from_fen("4k3/8/8/8/4P3/8/8/4R2K w - - 0 1").expect("valid FEN should parse");

    assert!(is_square_attacked(&clear_file, 60, Color::White));
    assert!(!is_square_attacked(&blocked_file, 60, Color::White));
    assert!(!is_square_attacked(&clear_file, 64, Color::White));
}

#[test]
fn square_attack_detection_finds_leapers_and_diagonals() {
    let pawn =
        Position::from_fen("4k3/8/8/8/8/3P4/8/7K w - - 0 1").expect("valid FEN should parse");
    let knight =
        Position::from_fen("4k3/8/8/8/8/8/5N2/7K w - - 0 1").expect("valid FEN should parse");
    let king = Position::from_fen("4k3/8/8/8/8/4K3/8/8 w - - 0 1").expect("valid FEN should parse");
    let bishop =
        Position::from_fen("4k3/8/8/1B6/8/8/8/7K w - - 0 1").expect("valid FEN should parse");

    assert!(is_square_attacked(&pawn, 28, Color::White));
    assert!(is_square_attacked(&knight, 28, Color::White));
    assert!(is_square_attacked(&king, 28, Color::White));
    assert!(is_square_attacked(&bishop, 60, Color::White));
}
