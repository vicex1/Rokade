pub mod attacks;
mod legal;
mod magic;

pub(crate) use legal::generate_legal_tactical_moves;
pub use legal::{
    generate_legal_moves, generate_pseudo_legal_moves, perft, perft_divide, MoveGenError,
};
