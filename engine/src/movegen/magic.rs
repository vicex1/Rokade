use std::sync::OnceLock;

const ROOK_DIRECTIONS: [(i8, i8); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const BISHOP_DIRECTIONS: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

const ROOK_MAGICS: [u64; 64] = [
    0x1a00108102004020,
    0x1040004020001000,
    0x6080200008821000,
    0x06000c18c0205200,
    0x0200201005080200,
    0x0180060080010400,
    0x4180008002000100,
    0x0080012444801300,
    0x8000800040008020,
    0x0002c00450002000,
    0x0080802000801000,
    0x8401807000180080,
    0x0000800400800800,
    0x400a004810040200,
    0x4034002208013004,
    0x0202000100a04a14,
    0x09c4288004844005,
    0x0490044000402000,
    0x0000808010002000,
    0x2100690021007000,
    0x0040808008000400,
    0x0842010100080400,
    0x008084000a101928,
    0x001202000400a851,
    0x0800820200210040,
    0x0820044240003000,
    0x0000200080100080,
    0x0100080080100080,
    0x4400040080080080,
    0x8010020080800400,
    0x6824018400100842,
    0x1000004200208104,
    0x2020804000800028,
    0x4080400081002100,
    0x9420802001801001,
    0x0142220042000810,
    0x2020080082800400,
    0x020a800200800400,
    0xc000819004000208,
    0x02c91c0042000089,
    0x0040400080008020,
    0x8000200040008080,
    0x0410028020088010,
    0x04052042000a0010,
    0x0011000800050010,
    0x1021000204010008,
    0x002008a102440010,
    0x80100404a4420005,
    0x4080002000c000c0,
    0x0400400081082900,
    0x0201002000441100,
    0x0140080080100080,
    0x0088800400080080,
    0x3a08040080020080,
    0x0420622108100400,
    0x6030a300d4018600,
    0x6000810022004012,
    0x1004201282400101,
    0x4020c19020000901,
    0x1190001101082005,
    0x4083000800621005,
    0x20c2000850014402,
    0x2020011008020084,
    0x800c0900408c1022,
];

const BISHOP_MAGICS: [u64; 64] = [
    0x8020080918013240,
    0x2310100129042012,
    0x2008080040840004,
    0x0002408100000141,
    0x0004042002000041,
    0x2012120220100020,
    0x0002009004101680,
    0x8a0100221b044040,
    0x2208903142080040,
    0x2820080220820200,
    0x404308008c208088,
    0x0200890401040000,
    0x0000820210002000,
    0x2200211008040010,
    0x000414041208450c,
    0x0800008d48221012,
    0x4440102004044082,
    0x0008004288610400,
    0x3001024802040010,
    0x0102288802024018,
    0x0004001611200000,
    0x4001030a00860900,
    0x1847220404024600,
    0x00818020440c2908,
    0x0104404005100404,
    0x8010100002240148,
    0x0801100159040222,
    0x0814080004005050,
    0x0401010110104000,
    0x0203060009081903,
    0x0082020c00849084,
    0x0014010008290101,
    0x244404420c541080,
    0x0808011000042430,
    0x8c52004115100110,
    0x4001c00808008200,
    0x0004080200002008,
    0x0a02008104420044,
    0x005001020a004202,
    0x0300820208804108,
    0xc00118021124c100,
    0x0802420a1082a003,
    0x0005008a40402401,
    0x0000802018007100,
    0x0084400082021120,
    0x8004140494080201,
    0x0879790102040400,
    0x0054080040530100,
    0x940a011008068000,
    0x0219141202020101,
    0x0012322284304320,
    0x000a020020881400,
    0x1820102020410002,
    0x0820300410842208,
    0x02928441180a0010,
    0x0024010c54008000,
    0x0808140884100810,
    0x0001002484100908,
    0x0308002440441002,
    0x100000000c420204,
    0x48824181c0282210,
    0x8002044083040100,
    0x00482420c8024080,
    0x00221024281c4040,
];

struct MagicEntry {
    mask: u64,
    multiplier: u64,
    shift: u32,
    attacks: Vec<u64>,
}

impl MagicEntry {
    fn new(square: u8, multiplier: u64, directions: &[(i8, i8)]) -> Self {
        let mask = relevant_mask(square, directions);
        let relevant_bits = mask.count_ones();
        let shift = 64 - relevant_bits;
        let table_size = 1usize << relevant_bits;
        let mut attacks = vec![0; table_size];
        let mut filled = vec![false; table_size];
        let mut occupancy = 0;

        loop {
            let index = magic_index(occupancy, mask, multiplier, shift);
            let attack = sliding_attacks_ray(square, occupancy, directions);
            assert!(
                !filled[index] || attacks[index] == attack,
                "invalid magic multiplier for square {square}"
            );
            attacks[index] = attack;
            filled[index] = true;

            occupancy = occupancy.wrapping_sub(mask) & mask;
            if occupancy == 0 {
                break;
            }
        }

        Self {
            mask,
            multiplier,
            shift,
            attacks,
        }
    }

    fn lookup(&self, occupancy: u64) -> u64 {
        let index = magic_index(occupancy, self.mask, self.multiplier, self.shift);
        self.attacks[index]
    }
}

struct MagicTables {
    rooks: Vec<MagicEntry>,
    bishops: Vec<MagicEntry>,
}

impl MagicTables {
    fn new() -> Self {
        Self {
            rooks: entries(&ROOK_MAGICS, &ROOK_DIRECTIONS),
            bishops: entries(&BISHOP_MAGICS, &BISHOP_DIRECTIONS),
        }
    }
}

static MAGIC_TABLES: OnceLock<MagicTables> = OnceLock::new();

fn tables() -> &'static MagicTables {
    MAGIC_TABLES.get_or_init(MagicTables::new)
}

pub(super) fn rook_attacks(square: u8, occupancy: u64) -> u64 {
    if square >= 64 {
        return 0;
    }
    tables().rooks[square as usize].lookup(occupancy)
}

pub(super) fn bishop_attacks(square: u8, occupancy: u64) -> u64 {
    if square >= 64 {
        return 0;
    }
    tables().bishops[square as usize].lookup(occupancy)
}

pub(super) fn rook_attacks_ray(square: u8, occupancy: u64) -> u64 {
    sliding_attacks_ray(square, occupancy, &ROOK_DIRECTIONS)
}

pub(super) fn bishop_attacks_ray(square: u8, occupancy: u64) -> u64 {
    sliding_attacks_ray(square, occupancy, &BISHOP_DIRECTIONS)
}

fn entries(multipliers: &[u64; 64], directions: &[(i8, i8)]) -> Vec<MagicEntry> {
    multipliers
        .iter()
        .enumerate()
        .map(|(square, multiplier)| MagicEntry::new(square as u8, *multiplier, directions))
        .collect()
}

fn magic_index(occupancy: u64, mask: u64, multiplier: u64, shift: u32) -> usize {
    ((occupancy & mask).wrapping_mul(multiplier) >> shift) as usize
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

fn sliding_attacks_ray(square: u8, occupancy: u64, directions: &[(i8, i8)]) -> u64 {
    if square >= 64 {
        return 0;
    }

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

const fn bit(square: u8) -> u64 {
    1u64 << square
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rook_magic_matches_ray_attacks_for_every_relevant_occupancy() {
        for square in 0..64 {
            let entry = &tables().rooks[square];
            assert_all_occupancies_match(square as u8, entry, &ROOK_DIRECTIONS);
        }
    }

    #[test]
    fn bishop_magic_matches_ray_attacks_for_every_relevant_occupancy() {
        for square in 0..64 {
            let entry = &tables().bishops[square];
            assert_all_occupancies_match(square as u8, entry, &BISHOP_DIRECTIONS);
        }
    }

    fn assert_all_occupancies_match(square: u8, entry: &MagicEntry, directions: &[(i8, i8)]) {
        let mut occupancy = 0;
        let outside_mask = !entry.mask;
        loop {
            let occupancy_with_irrelevant_bits = occupancy | outside_mask;
            assert_eq!(
                entry.lookup(occupancy_with_irrelevant_bits),
                sliding_attacks_ray(square, occupancy_with_irrelevant_bits, directions),
                "attack mismatch on square {square}, occupancy {occupancy:#018x}"
            );

            occupancy = occupancy.wrapping_sub(entry.mask) & entry.mask;
            if occupancy == 0 {
                break;
            }
        }
    }
}
