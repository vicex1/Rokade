use chess_engine::{
    board::{Move, Position},
    movegen::{generate_legal_moves, perft},
};

const START_POSITION: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
const POSITION_3: &str = "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1";
const POSITION_4: &str = "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1";
const POSITION_5: &str = "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8";
const POSITION_6: &str = "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10";

#[test]
fn reference_perft_positions_match_through_depth_three() {
    assert_perft(START_POSITION, &[20, 400, 8_902]);
    assert_perft(KIWIPETE, &[48, 2_039, 97_862]);
    assert_perft(POSITION_3, &[14, 191, 2_812]);
    assert_perft(POSITION_4, &[6, 264, 9_467]);
    assert_perft(POSITION_5, &[44, 1_486, 62_379]);
    assert_perft(POSITION_6, &[46, 2_079, 89_890]);
}

#[test]
#[ignore = "deep Phase 1 acceptance; run in release mode"]
fn full_reference_perft_suite() {
    assert_perft(
        START_POSITION,
        &[20, 400, 8_902, 197_281, 4_865_609, 119_060_324],
    );
    assert_perft(KIWIPETE, &[48, 2_039, 97_862, 4_085_603, 193_690_690]);
    assert_perft(POSITION_3, &[14, 191, 2_812, 43_238, 674_624]);
    assert_perft(POSITION_4, &[6, 264, 9_467, 422_333]);
    assert_perft(POSITION_5, &[44, 1_486, 62_379, 2_103_487]);
    assert_perft(POSITION_6, &[46, 2_079, 89_890, 3_894_594]);
}

#[test]
fn promotions_castling_and_pins_are_handled() {
    let mut promotion = Position::from_fen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1").expect("valid FEN");
    let promotions: Vec<_> = generate_legal_moves(&mut promotion)
        .expect("both kings exist")
        .into_iter()
        .filter(|mv| mv.from == 48 && mv.to == 56 && mv.promotion.is_some())
        .collect();
    assert_eq!(promotions.len(), 4);

    let mut open_castling =
        Position::from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").expect("valid FEN");
    let castles: Vec<_> = generate_legal_moves(&mut open_castling)
        .expect("both kings exist")
        .into_iter()
        .filter(|mv| mv.from == 4 && (mv.to == 2 || mv.to == 6))
        .collect();
    assert_eq!(castles.len(), 2);

    let mut pinned_knight =
        Position::from_fen("k3r3/8/8/8/8/8/4N3/4K3 w - - 0 1").expect("valid FEN");
    let legal_moves = generate_legal_moves(&mut pinned_knight).expect("both kings exist");
    assert!(!legal_moves.iter().any(|mv| mv.from == 12));
}

#[test]
fn castling_through_attack_and_en_passant_discovered_check_are_rejected() {
    let mut attacked_castle =
        Position::from_fen("k4r2/8/8/8/8/8/8/4K2R w K - 0 1").expect("valid FEN");
    let legal_moves = generate_legal_moves(&mut attacked_castle).expect("both kings exist");
    assert!(!legal_moves.contains(&Move::new(4, 6)));

    let mut discovered_check =
        Position::from_fen("k7/8/8/K4pPr/8/8/8/8 w - f6 0 1").expect("valid FEN");
    let legal_moves = generate_legal_moves(&mut discovered_check).expect("both kings exist");
    assert!(!legal_moves.contains(&Move::new(38, 45)));
}

fn assert_perft(fen: &str, expected: &[u64]) {
    for (depth, expected_nodes) in expected.iter().enumerate() {
        let mut position = Position::from_fen(fen).expect("reference FEN should parse");
        let before = position.clone();
        let actual = perft(&mut position, depth as u8 + 1).expect("perft should succeed");
        assert_eq!(
            actual,
            *expected_nodes,
            "perft mismatch at depth {} for {fen}",
            depth + 1
        );
        assert_eq!(position, before, "perft must restore the root position");
    }
}
