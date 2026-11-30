const ROOK_DIRECTIONS: [(i8, i8); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const BISHOP_DIRECTIONS: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

fn main() {
    let mut random_state = 0x243f_6a88_85a3_08d3;
    print_magics("ROOK_MAGICS", false, &mut random_state);
    print_magics("BISHOP_MAGICS", true, &mut random_state);
}

fn print_magics(name: &str, bishop: bool, random_state: &mut u64) {
    println!("const {name}: [u64; 64] = [");
    for square in 0..64 {
        let magic = find_magic(square, bishop, random_state);
        println!("    0x{magic:016x},");
        eprintln!("generated {name} for square {square}");
    }
    println!("];");
}

fn find_magic(square: u8, bishop: bool, random_state: &mut u64) -> u64 {
    let directions = if bishop {
        &BISHOP_DIRECTIONS
    } else {
        &ROOK_DIRECTIONS
    };
    let mask = relevant_mask(square, directions);
    let bits = mask.count_ones();
    let shift = 64 - bits;
    let subset_count = 1usize << bits;
    let mut occupancies = Vec::with_capacity(subset_count);
    let mut attacks = Vec::with_capacity(subset_count);
    let mut occupancy = 0;
    for _ in 0..subset_count {
        occupancies.push(occupancy);
        attacks.push(sliding_attacks(square, occupancy, directions));
        occupancy = occupancy.wrapping_sub(mask) & mask;
    }

    let mut used_attacks = vec![0; subset_count];
    let mut epochs = vec![0u32; subset_count];
    let mut epoch = 0u32;
    for _ in 0..100_000_000u32 {
        let magic = random_sparse(random_state);
        if (mask.wrapping_mul(magic) & 0xff00_0000_0000_0000).count_ones() < 6 {
            continue;
        }

        epoch = epoch.wrapping_add(1);
        let mut valid = true;
        for index in 0..subset_count {
            let magic_index = (occupancies[index].wrapping_mul(magic) >> shift) as usize;
            if epochs[magic_index] != epoch {
                epochs[magic_index] = epoch;
                used_attacks[magic_index] = attacks[index];
            } else if used_attacks[magic_index] != attacks[index] {
                valid = false;
                break;
            }
        }
        if valid {
            return magic;
        }
    }

    panic!("failed to find magic for square {square}, bishop={bishop}");
}

fn relevant_mask(square: u8, directions: &[(i8, i8)]) -> u64 {
    let file = (square % 8) as i8;
    let rank = (square / 8) as i8;
    let mut mask = 0;
    for (file_offset, rank_offset) in directions {
        let mut next_file = file + file_offset;
        let mut next_rank = rank + rank_offset;
        while (0..8).contains(&next_file) && (0..8).contains(&next_rank) {
            let beyond_file = next_file + file_offset;
            let beyond_rank = next_rank + rank_offset;
            if !(0..8).contains(&beyond_file) || !(0..8).contains(&beyond_rank) {
                break;
            }
            mask |= bit(next_rank as u8 * 8 + next_file as u8);
            next_file = beyond_file;
            next_rank = beyond_rank;
        }
    }
    mask
}

fn sliding_attacks(square: u8, occupancy: u64, directions: &[(i8, i8)]) -> u64 {
    let file = (square % 8) as i8;
    let rank = (square / 8) as i8;
    let mut attacks = 0;
    for (file_offset, rank_offset) in directions {
        let mut next_file = file + file_offset;
        let mut next_rank = rank + rank_offset;
        while (0..8).contains(&next_file) && (0..8).contains(&next_rank) {
            let target = next_rank as u8 * 8 + next_file as u8;
            let target_bit = bit(target);
            attacks |= target_bit;
            if occupancy & target_bit != 0 {
                break;
            }
            next_file += file_offset;
            next_rank += rank_offset;
        }
    }
    attacks
}

fn random_sparse(state: &mut u64) -> u64 {
    random_u64(state) & random_u64(state) & random_u64(state)
}

fn random_u64(state: &mut u64) -> u64 {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    state.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

const fn bit(square: u8) -> u64 {
    1u64 << square
}
