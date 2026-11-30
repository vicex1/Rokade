use super::{Color, PieceKind};

struct ZobristKeys {
    pieces: [[[u64; 64]; 6]; 2],
    side_to_move: u64,
    castling_rights: [u64; 4],
    en_passant_files: [u64; 8],
}

const fn generate_keys() -> ZobristKeys {
    let mut keys = ZobristKeys {
        pieces: [[[0; 64]; 6]; 2],
        side_to_move: 0,
        castling_rights: [0; 4],
        en_passant_files: [0; 8],
    };
    let mut seed = 0x6a09_e667_f3bc_c909;

    let mut color = 0;
    while color < 2 {
        let mut piece = 0;
        while piece < 6 {
            let mut square = 0;
            while square < 64 {
                keys.pieces[color][piece][square] = next_random(&mut seed);
                square += 1;
            }
            piece += 1;
        }
        color += 1;
    }

    keys.side_to_move = next_random(&mut seed);

    let mut right = 0;
    while right < 4 {
        keys.castling_rights[right] = next_random(&mut seed);
        right += 1;
    }

    let mut file = 0;
    while file < 8 {
        keys.en_passant_files[file] = next_random(&mut seed);
        file += 1;
    }

    keys
}

const fn next_random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut value = *seed;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

const KEYS: ZobristKeys = generate_keys();

pub(super) fn piece_key(color: Color, piece: PieceKind, square: u8) -> u64 {
    KEYS.pieces[color.index()][piece.index()][square as usize]
}

pub(super) fn side_to_move_key() -> u64 {
    KEYS.side_to_move
}

pub(super) fn castling_key(right: usize) -> u64 {
    KEYS.castling_rights[right]
}

pub(super) fn en_passant_key(file: u8) -> u64 {
    KEYS.en_passant_files[file as usize]
}
