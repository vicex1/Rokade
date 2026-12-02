mod tablebase;

pub(crate) use tablebase::SyzygyTablebases;

use std::{
    cmp::Reverse,
    error::Error,
    fmt,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, RwLock,
    },
    thread,
    time::{Duration, Instant},
};

use crate::{
    board::{Color, Move, MoveError, PieceKind, Position},
    eval::evaluate,
    movegen::{
        attacks::is_square_attacked, generate_legal_moves, generate_legal_tactical_moves,
        MoveGenError,
    },
};

const INFINITY: i32 = 32_000;
pub(crate) const MATE_SCORE: i32 = 30_000;
const MAX_DEPTH: u8 = 64;
const ASPIRATION_WINDOW: i32 = 100;
const MAX_QUIESCENCE_PLY: u8 = 32;
const MAX_QUIESCENCE_CHECK_PLY: u8 = 1;
const TRANSPOSITION_TABLE_SIZE: usize = 1 << 18;
const MAX_EXTENDED_PLY: u8 = MAX_DEPTH * 2;
const MAX_SEARCH_PLY: i32 = MAX_EXTENDED_PLY as i32 + MAX_QUIESCENCE_PLY as i32;
const SEARCH_PLY_COUNT: usize = MAX_SEARCH_PLY as usize + 1;
const MAX_HISTORY_SCORE: i32 = 16_384;
const MAX_THREADS: usize = 64;
const NULL_MOVE_MIN_DEPTH: u8 = 3;
const NULL_MOVE_CLOCK_LIMIT: u32 = 90;
const REVERSE_FUTILITY_MAX_DEPTH: u8 = 3;
const RAZORING_MAX_DEPTH: u8 = 2;
const RAZORING_MARGIN: i32 = 200;
const SCORE_STABILITY_THRESHOLD: i32 = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchParameter {
    AspirationWindow,
    NullMoveBaseReduction,
    ReverseFutilityMargin,
    LmrDeepReduction,
    RazoringMargin,
}

impl SearchParameter {
    pub fn from_name(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("AspirationWindow") {
            Some(Self::AspirationWindow)
        } else if name.eq_ignore_ascii_case("NullMoveBaseReduction") {
            Some(Self::NullMoveBaseReduction)
        } else if name.eq_ignore_ascii_case("ReverseFutilityMargin") {
            Some(Self::ReverseFutilityMargin)
        } else if name.eq_ignore_ascii_case("LmrDeepReduction") {
            Some(Self::LmrDeepReduction)
        } else if name.eq_ignore_ascii_case("RazoringMargin") {
            Some(Self::RazoringMargin)
        } else {
            None
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::AspirationWindow => "AspirationWindow",
            Self::NullMoveBaseReduction => "NullMoveBaseReduction",
            Self::ReverseFutilityMargin => "ReverseFutilityMargin",
            Self::LmrDeepReduction => "LmrDeepReduction",
            Self::RazoringMargin => "RazoringMargin",
        }
    }

    pub const fn bounds(self) -> (i32, i32) {
        match self {
            Self::AspirationWindow => (25, 300),
            Self::NullMoveBaseReduction | Self::LmrDeepReduction => (1, 3),
            Self::ReverseFutilityMargin => (40, 160),
            Self::RazoringMargin => (100, 400),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SearchTuning {
    pub aspiration_window: i32,
    pub null_move_base_reduction: u8,
    pub reverse_futility_margin: i32,
    pub lmr_deep_reduction: u8,
    pub razoring_margin: i32,
}

impl Default for SearchTuning {
    fn default() -> Self {
        Self {
            aspiration_window: ASPIRATION_WINDOW,
            null_move_base_reduction: 2,
            reverse_futility_margin: 90,
            lmr_deep_reduction: 2,
            razoring_margin: RAZORING_MARGIN,
        }
    }
}

impl SearchTuning {
    pub fn set_parameter(&mut self, parameter: SearchParameter, value: i32) -> Result<(), String> {
        let (minimum, maximum) = parameter.bounds();
        if !(minimum..=maximum).contains(&value) {
            return Err(format!(
                "{} must be between {minimum} and {maximum}",
                parameter.name()
            ));
        }

        match parameter {
            SearchParameter::AspirationWindow => self.aspiration_window = value,
            SearchParameter::NullMoveBaseReduction => {
                self.null_move_base_reduction =
                    u8::try_from(value).expect("validated parameter fits in u8");
            }
            SearchParameter::ReverseFutilityMargin => self.reverse_futility_margin = value,
            SearchParameter::LmrDeepReduction => {
                self.lmr_deep_reduction =
                    u8::try_from(value).expect("validated parameter fits in u8");
            }
            SearchParameter::RazoringMargin => self.razoring_margin = value,
        }
        Ok(())
    }

    pub const fn parameter(self, parameter: SearchParameter) -> i32 {
        match parameter {
            SearchParameter::AspirationWindow => self.aspiration_window,
            SearchParameter::NullMoveBaseReduction => self.null_move_base_reduction as i32,
            SearchParameter::ReverseFutilityMargin => self.reverse_futility_margin,
            SearchParameter::LmrDeepReduction => self.lmr_deep_reduction as i32,
            SearchParameter::RazoringMargin => self.razoring_margin,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SearchLimits {
    pub depth: Option<u8>,
    pub nodes: Option<u64>,
    pub soft_deadline: Option<Instant>,
    pub deadline: Option<Instant>,
    pub threads: usize,
    pub tuning: SearchTuning,
}

impl Default for SearchLimits {
    fn default() -> Self {
        Self {
            depth: None,
            nodes: None,
            soft_deadline: None,
            deadline: None,
            threads: 1,
            tuning: SearchTuning::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SearchInfo {
    pub depth: u8,
    pub score: i32,
    pub nodes: u64,
    pub elapsed: Duration,
    pub pv: Vec<Move>,
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub best_move: Option<Move>,
    pub score: i32,
    pub depth: u8,
    pub nodes: u64,
    pub elapsed: Duration,
}

#[derive(Debug)]
pub enum SearchError {
    MoveGeneration(MoveGenError),
    InvalidMove(MoveError),
    TablebaseProbe(String),
    WorkerTerminated,
}

impl fmt::Display for SearchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MoveGeneration(error) => write!(formatter, "move generation failed: {error}"),
            Self::InvalidMove(error) => {
                write!(formatter, "search generated an invalid move: {error}")
            }
            Self::TablebaseProbe(error) => write!(formatter, "{error}"),
            Self::WorkerTerminated => write!(formatter, "a search worker terminated unexpectedly"),
        }
    }
}

impl Error for SearchError {}

impl From<MoveGenError> for SearchError {
    fn from(error: MoveGenError) -> Self {
        Self::MoveGeneration(error)
    }
}

impl From<MoveError> for SearchError {
    fn from(error: MoveError) -> Self {
        Self::InvalidMove(error)
    }
}

struct NodeResult {
    score: i32,
    pv: Vec<Move>,
    repetition_dependent: bool,
}

#[derive(Clone, Copy)]
struct SearchWindow {
    alpha: i32,
    beta: i32,
}

#[derive(Clone, Copy)]
struct SearchContext {
    allow_null_move: bool,
    allow_singular_extensions: bool,
    previous_move: Option<Move>,
    excluded_move: Option<Move>,
}

impl SearchContext {
    fn normal(previous_move: Option<Move>) -> Self {
        Self {
            allow_null_move: true,
            allow_singular_extensions: true,
            previous_move,
            excluded_move: None,
        }
    }

    fn null() -> Self {
        Self {
            allow_null_move: false,
            allow_singular_extensions: false,
            previous_move: None,
            excluded_move: None,
        }
    }

    fn singular_verification(previous_move: Option<Move>, excluded_move: Move) -> Self {
        Self {
            allow_null_move: false,
            allow_singular_extensions: false,
            previous_move,
            excluded_move: Some(excluded_move),
        }
    }
}

struct ChildSearch {
    depth: u8,
    window: SearchWindow,
    ply: u8,
    is_first_move: bool,
    reduction: u8,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum TranspositionBound {
    Exact,
    Lower,
    Upper,
}

#[derive(Clone, Copy)]
struct TranspositionEntry {
    key: u64,
    halfmove_clock: u32,
    depth: u8,
    score: i32,
    bound: TranspositionBound,
    best_move: Option<Move>,
}

struct Searcher<'a> {
    limits: SearchLimits,
    stop: &'a AtomicBool,
    cancel: &'a AtomicBool,
    shared_nodes: Option<Arc<AtomicU64>>,
    start: Instant,
    nodes: u64,
    previous_pv: Vec<Move>,
    transposition_table: Vec<Option<TranspositionEntry>>,
    shared_table: Option<Arc<RwLock<Vec<Option<TranspositionEntry>>>>>,
    repetition_keys: Vec<Option<u64>>,
    killers: [[Option<Move>; 2]; SEARCH_PLY_COUNT],
    history_scores: [i32; 64 * 64],
    counter_moves: [Option<Move>; 64 * 64],
}

enum WorkerEvent {
    Info(SearchInfo),
    Done(usize, Result<SearchResult, SearchError>),
}

struct WorkerResources<'a> {
    stop: &'a AtomicBool,
    cancel: &'a AtomicBool,
    shared_nodes: Option<Arc<AtomicU64>>,
    shared_table: Option<Arc<RwLock<Vec<Option<TranspositionEntry>>>>>,
    initial_move: Option<Move>,
    repetition_keys: Vec<Option<u64>>,
}

pub fn search(
    position: &mut Position,
    limits: SearchLimits,
    stop: &AtomicBool,
    report: impl FnMut(SearchInfo),
) -> Result<SearchResult, SearchError> {
    let repetition_keys = [repetition_key(position)?];
    search_with_tablebases(position, limits, stop, None, &repetition_keys, report)
}

pub(crate) fn search_with_tablebases(
    position: &mut Position,
    limits: SearchLimits,
    stop: &AtomicBool,
    tablebases: Option<&SyzygyTablebases>,
    repetition_history: &[u64],
    mut report: impl FnMut(SearchInfo),
) -> Result<SearchResult, SearchError> {
    let start = Instant::now();
    let mut repetition_keys = repetition_history
        .iter()
        .copied()
        .map(Some)
        .collect::<Vec<_>>();
    let root_key = repetition_key(position)?;
    if repetition_keys.last().copied().flatten() != Some(root_key) {
        repetition_keys.push(Some(root_key));
    }

    if is_threefold_repetition(&repetition_keys, root_key, position.halfmove_clock) {
        let mut root_position = position.clone();
        let best_move = generate_legal_moves(&mut root_position)?.first().copied();
        report(SearchInfo {
            depth: 0,
            score: 0,
            nodes: 0,
            elapsed: start.elapsed(),
            pv: best_move.into_iter().collect(),
        });
        return Ok(SearchResult {
            best_move,
            score: 0,
            depth: 0,
            nodes: 0,
            elapsed: start.elapsed(),
        });
    }

    if let Some(tablebases) = tablebases {
        if let Some((best_move, score)) = tablebases
            .probe_root(position)
            .map_err(SearchError::TablebaseProbe)?
        {
            report(SearchInfo {
                depth: 0,
                score,
                nodes: 0,
                elapsed: start.elapsed(),
                pv: vec![best_move],
            });
            return Ok(SearchResult {
                best_move: Some(best_move),
                score,
                depth: 0,
                nodes: 0,
                elapsed: start.elapsed(),
            });
        }
    }

    let threads = limits.threads.clamp(1, MAX_THREADS);
    if threads == 1 {
        return search_single(
            position,
            limits,
            WorkerResources {
                stop,
                cancel: stop,
                shared_nodes: None,
                shared_table: None,
                initial_move: None,
                repetition_keys,
            },
            report,
        );
    }

    search_parallel(position, limits, stop, threads, repetition_keys, report)
}

fn search_single(
    position: &mut Position,
    limits: SearchLimits,
    resources: WorkerResources<'_>,
    mut report: impl FnMut(SearchInfo),
) -> Result<SearchResult, SearchError> {
    let WorkerResources {
        stop,
        cancel,
        shared_nodes,
        shared_table,
        initial_move,
        repetition_keys,
    } = resources;
    let start = Instant::now();
    let legal_moves = generate_legal_moves(position)?;
    let mut searcher = Searcher {
        limits,
        stop,
        cancel,
        shared_nodes,
        start,
        nodes: 0,
        previous_pv: Vec::new(),
        transposition_table: vec![None; TRANSPOSITION_TABLE_SIZE],
        shared_table,
        repetition_keys,
        killers: [[None; 2]; SEARCH_PLY_COUNT],
        history_scores: [0; 64 * 64],
        counter_moves: [None; 64 * 64],
    };

    if legal_moves.is_empty() {
        let score = if in_check(position) { -MATE_SCORE } else { 0 };
        return Ok(searcher.result(None, score, 0));
    }

    let mut best_move = legal_moves.first().copied();
    let mut best_score = evaluate(position);
    let mut completed_depth = 0;
    let mut preferred_move = initial_move;
    let max_depth = limits.depth.unwrap_or(MAX_DEPTH).min(MAX_DEPTH);
    let mut soft_deadline = limits.soft_deadline;
    let soft_extension = limits
        .soft_deadline
        .map(|deadline| deadline.saturating_duration_since(start) / 2)
        .unwrap_or_default()
        .max(Duration::from_millis(10));
    let mut previous_iteration_move = None;
    let mut previous_iteration_score = best_score;

    report(SearchInfo {
        depth: 0,
        score: best_score,
        nodes: searcher.node_count(),
        elapsed: searcher.start.elapsed(),
        pv: best_move.into_iter().collect(),
    });

    for depth in 1..=max_depth {
        let Some(result) = searcher.search_root_with_aspiration(
            position,
            &legal_moves,
            depth,
            preferred_move,
            best_score,
        )?
        else {
            break;
        };

        best_move = result.pv.first().copied().or(best_move);
        best_score = result.score;
        completed_depth = depth;
        preferred_move = best_move;
        searcher.previous_pv.clone_from(&result.pv);
        report(SearchInfo {
            depth,
            score: best_score,
            nodes: searcher.node_count(),
            elapsed: searcher.start.elapsed(),
            pv: result.pv,
        });

        if searcher.should_stop() {
            break;
        }
        if soft_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            let unstable_move = previous_iteration_move.is_some_and(|mv| Some(mv) != best_move);
            let unstable_score =
                (best_score - previous_iteration_score).abs() >= SCORE_STABILITY_THRESHOLD;
            if unstable_move || unstable_score {
                if let Some(deadline) =
                    soft_deadline.and_then(|deadline| deadline.checked_add(soft_extension))
                {
                    soft_deadline = Some(
                        limits
                            .deadline
                            .map_or(deadline, |hard_deadline| deadline.min(hard_deadline)),
                    );
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        previous_iteration_move = best_move;
        previous_iteration_score = best_score;
    }

    Ok(searcher.result(best_move, best_score, completed_depth))
}

fn search_parallel(
    position: &Position,
    limits: SearchLimits,
    stop: &AtomicBool,
    threads: usize,
    repetition_keys: Vec<Option<u64>>,
    mut report: impl FnMut(SearchInfo),
) -> Result<SearchResult, SearchError> {
    let cancel = Arc::new(AtomicBool::new(false));
    let shared_nodes = Arc::new(AtomicU64::new(0));
    let shared_table = Arc::new(RwLock::new(vec![None; TRANSPOSITION_TABLE_SIZE]));
    let mut root_position = position.clone();
    let root_moves = generate_legal_moves(&mut root_position)?;
    let (sender, receiver) = mpsc::channel();
    let mut outcomes = std::iter::repeat_with(|| None)
        .take(threads)
        .collect::<Vec<Option<Result<SearchResult, SearchError>>>>();

    thread::scope(|scope| {
        for worker_id in 0..threads {
            let sender = sender.clone();
            let shared_nodes = Arc::clone(&shared_nodes);
            let shared_table = Arc::clone(&shared_table);
            let worker_cancel = Arc::clone(&cancel);
            let worker_position = position.clone();
            let worker_repetition_keys = repetition_keys.clone();
            let worker_limits = SearchLimits {
                threads: 1,
                ..limits
            };
            let initial_move = if worker_id == 0 {
                None
            } else {
                root_moves.get(worker_id % root_moves.len().max(1)).copied()
            };

            scope.spawn(move || {
                let mut worker_position = worker_position;
                let result = search_single(
                    &mut worker_position,
                    worker_limits,
                    WorkerResources {
                        stop,
                        cancel: &worker_cancel,
                        shared_nodes: Some(shared_nodes),
                        shared_table: Some(shared_table),
                        initial_move,
                        repetition_keys: worker_repetition_keys,
                    },
                    |info| {
                        if worker_id == 0 {
                            let _ = sender.send(WorkerEvent::Info(info));
                        }
                    },
                );
                if worker_id == 0 || result.is_err() {
                    worker_cancel.store(true, Ordering::Relaxed);
                }
                let _ = sender.send(WorkerEvent::Done(worker_id, result));
            });
        }
        drop(sender);

        let mut completed_workers = 0;
        while let Ok(event) = receiver.recv() {
            match event {
                WorkerEvent::Info(info) => report(info),
                WorkerEvent::Done(worker_id, result) => {
                    if result.is_err() {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    outcomes[worker_id] = Some(result);
                    completed_workers += 1;
                    if completed_workers == threads {
                        break;
                    }
                }
            }
        }
    });

    let mut leader_result = None;
    for outcome in outcomes.into_iter().flatten() {
        match outcome {
            Ok(result) if leader_result.is_none() => leader_result = Some(result),
            Ok(_) => {}
            Err(error) => return Err(error),
        }
    }
    let mut result = leader_result.ok_or(SearchError::WorkerTerminated)?;
    result.nodes = shared_nodes.load(Ordering::Relaxed);
    Ok(result)
}

impl Searcher<'_> {
    fn result(&self, best_move: Option<Move>, score: i32, depth: u8) -> SearchResult {
        SearchResult {
            best_move,
            score,
            depth,
            nodes: self.node_count(),
            elapsed: self.start.elapsed(),
        }
    }

    fn node_count(&self) -> u64 {
        self.shared_nodes
            .as_ref()
            .map_or(self.nodes, |nodes| nodes.load(Ordering::Relaxed))
    }

    fn visit_node(&mut self) -> bool {
        if let Some(nodes) = &self.shared_nodes {
            let mut current = nodes.load(Ordering::Relaxed);
            loop {
                if self.limits.nodes.is_some_and(|limit| current >= limit) {
                    return false;
                }
                match nodes.compare_exchange_weak(
                    current,
                    current.saturating_add(1),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => break,
                    Err(updated) => current = updated,
                }
            }
        } else {
            if self.limits.nodes.is_some_and(|limit| self.nodes >= limit) {
                return false;
            }
            self.nodes = self.nodes.saturating_add(1);
        }
        true
    }

    fn should_stop(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
            || self.cancel.load(Ordering::Relaxed)
            || self
                .limits
                .nodes
                .is_some_and(|limit| self.node_count() >= limit)
            || self
                .limits
                .deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
    }

    fn is_repetition(&self, position: &mut Position) -> Result<bool, SearchError> {
        let key = repetition_key(position)?;
        Ok(is_threefold_repetition(
            &self.repetition_keys,
            key,
            position.halfmove_clock,
        ))
    }

    fn probe_transposition_table(&self, position: &Position) -> Option<TranspositionEntry> {
        let key = position.zobrist_key();
        let index = key as usize & (TRANSPOSITION_TABLE_SIZE - 1);
        let entry = if let Some(table) = &self.shared_table {
            table
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)[index]
        } else {
            self.transposition_table[index]
        };
        entry.filter(|entry| entry.key == key && entry.halfmove_clock == position.halfmove_clock)
    }

    fn store_transposition_table(
        &mut self,
        position: &Position,
        depth: u8,
        score: i32,
        bound: TranspositionBound,
        best_move: Option<Move>,
        ply: u8,
    ) {
        let key = position.zobrist_key();
        let index = key as usize & (TRANSPOSITION_TABLE_SIZE - 1);
        let entry = TranspositionEntry {
            key,
            halfmove_clock: position.halfmove_clock,
            depth,
            score: score_to_transposition_table(score, ply),
            bound,
            best_move,
        };
        if let Some(table) = &self.shared_table {
            let mut table = table
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Self::replace_transposition_entry(&mut table[index], entry);
        } else {
            Self::replace_transposition_entry(&mut self.transposition_table[index], entry);
        }
    }

    fn replace_transposition_entry(
        slot: &mut Option<TranspositionEntry>,
        entry: TranspositionEntry,
    ) {
        let replace = slot.is_none_or(|current| {
            (current.key == entry.key && current.halfmove_clock == entry.halfmove_clock)
                || entry.depth >= current.depth
        });

        if replace {
            *slot = Some(entry);
        }
    }

    fn order_moves(
        &self,
        position: &Position,
        moves: &mut [Move],
        ply: u8,
        preferred_move: Option<Move>,
        counter_move: Option<Move>,
    ) {
        moves.sort_unstable_by_key(|mv| {
            Reverse(self.move_priority(position, *mv, ply, preferred_move, counter_move))
        });
    }

    fn record_quiet_cutoff(
        &mut self,
        position: &Position,
        mv: Move,
        ply: u8,
        depth: u8,
        previous_move: Option<Move>,
    ) {
        if is_tactical_move(position, mv) {
            return;
        }

        if let Some(killers) = self.killers.get_mut(usize::from(ply)) {
            if killers[0] != Some(mv) {
                killers[1] = killers[0];
                killers[0] = Some(mv);
            }
        }

        if let Some(previous_move) = previous_move {
            self.counter_moves[move_index(previous_move)] = Some(mv);
        }

        let history_index = move_index(mv);
        let bonus = (i32::from(depth) * i32::from(depth)).min(MAX_HISTORY_SCORE);
        let history_score = &mut self.history_scores[history_index];
        *history_score = (*history_score + bonus - *history_score * bonus / MAX_HISTORY_SCORE)
            .clamp(0, MAX_HISTORY_SCORE);
    }

    fn late_move_reduction(&self, mv: Move, ply: u8, move_number: usize, depth: u8) -> u8 {
        if depth < 3 || move_number < 3 {
            return 0;
        }

        if self
            .killers
            .get(usize::from(ply))
            .is_some_and(|killers| killers.contains(&Some(mv)))
        {
            return 0;
        }

        let history_score = self.history_scores[move_index(mv)];
        if history_score >= MAX_HISTORY_SCORE / 4 {
            return 0;
        }

        if depth >= 6 && move_number >= 6 {
            self.limits.tuning.lmr_deep_reduction
        } else {
            1
        }
    }

    fn counter_move_for(&self, previous_move: Option<Move>) -> Option<Move> {
        previous_move.and_then(|mv| self.counter_moves[move_index(mv)])
    }

    fn move_priority(
        &self,
        position: &Position,
        mv: Move,
        ply: u8,
        preferred_move: Option<Move>,
        counter_move: Option<Move>,
    ) -> i32 {
        if preferred_move == Some(mv) {
            return 2_000_000;
        }

        if let Some(promotion) = mv.promotion {
            return 1_000_000 + piece_value(promotion);
        }

        let captured = position.piece_at(mv.to).map(|(_, kind)| kind).or_else(|| {
            (position.en_passant_square() == Some(mv.to)
                && position
                    .piece_at(mv.from)
                    .is_some_and(|(_, kind)| kind == PieceKind::Pawn))
            .then_some(PieceKind::Pawn)
        });
        if let Some(captured) = captured {
            let attacker = position
                .piece_at(mv.from)
                .map(|(_, kind)| piece_value(kind))
                .unwrap_or(0);
            return 100_000 + piece_value(captured) * 16 - attacker;
        }

        if self
            .killers
            .get(usize::from(ply))
            .is_some_and(|killers| killers[0] == Some(mv))
        {
            return 90_000;
        }
        if self
            .killers
            .get(usize::from(ply))
            .is_some_and(|killers| killers[1] == Some(mv))
        {
            return 80_000;
        }
        if counter_move == Some(mv) {
            return 70_000;
        }

        self.history_scores[move_index(mv)]
    }

    fn search_root_with_aspiration(
        &mut self,
        position: &mut Position,
        legal_moves: &[Move],
        depth: u8,
        preferred_move: Option<Move>,
        previous_score: i32,
    ) -> Result<Option<NodeResult>, SearchError> {
        let mut delta = self.limits.tuning.aspiration_window;
        let mut window = if depth == 1 {
            SearchWindow {
                alpha: -INFINITY,
                beta: INFINITY,
            }
        } else {
            SearchWindow {
                alpha: (previous_score - delta).max(-INFINITY),
                beta: (previous_score + delta).min(INFINITY),
            }
        };

        loop {
            let Some(result) =
                self.search_root(position, legal_moves, depth, preferred_move, window)?
            else {
                return Ok(None);
            };

            if result.score <= window.alpha {
                window.alpha = window.alpha.saturating_sub(delta).max(-INFINITY);
            } else if result.score >= window.beta {
                window.beta = window.beta.saturating_add(delta).min(INFINITY);
            } else {
                return Ok(Some(result));
            }

            delta = delta.saturating_mul(2).min(INFINITY);
        }
    }

    fn search_root(
        &mut self,
        position: &mut Position,
        legal_moves: &[Move],
        depth: u8,
        preferred_move: Option<Move>,
        window: SearchWindow,
    ) -> Result<Option<NodeResult>, SearchError> {
        if self.should_stop() {
            return Ok(None);
        }
        if !self.visit_node() {
            return Ok(None);
        }

        let mut moves = legal_moves.to_vec();
        self.order_moves(position, &mut moves, 0, preferred_move, None);
        let extension = u8::from(in_check(position));
        let child_depth = depth.saturating_sub(1).saturating_add(extension);
        let mut alpha = window.alpha;
        let beta = window.beta;
        let mut best = NodeResult {
            score: -INFINITY,
            pv: Vec::new(),
            repetition_dependent: false,
        };

        for mv in moves {
            if self.should_stop() {
                return Ok(None);
            }

            let first_move = best.pv.is_empty();
            let Some(child) = self.search_child(
                position,
                mv,
                ChildSearch {
                    depth: child_depth,
                    window: SearchWindow { alpha, beta },
                    ply: 1,
                    is_first_move: first_move,
                    reduction: 0,
                },
            )?
            else {
                return Ok(None);
            };
            best.repetition_dependent |= child.repetition_dependent;
            let score = -child.score;

            if score > best.score {
                best.score = score;
                best.pv.clear();
                best.pv.push(mv);
                best.pv.extend(child.pv);
            }
            alpha = alpha.max(score);
            if alpha >= beta {
                self.record_quiet_cutoff(position, mv, 0, depth, None);
                break;
            }
        }

        Ok(Some(best))
    }

    fn search_child(
        &mut self,
        position: &mut Position,
        mv: Move,
        child_search: ChildSearch,
    ) -> Result<Option<NodeResult>, SearchError> {
        let ChildSearch {
            depth,
            window,
            ply,
            is_first_move,
            reduction,
        } = child_search;
        let undo = position.make_move(mv)?;
        let key = match repetition_key(position) {
            Ok(key) => key,
            Err(error) => {
                position.unmake_move(undo);
                return Err(error);
            }
        };
        self.repetition_keys.push(Some(key));
        let reduction = if reduction > 0 && in_check(position) {
            0
        } else {
            reduction
        };
        let result = if is_first_move {
            self.negamax(
                position,
                depth,
                -window.beta,
                -window.alpha,
                ply,
                SearchContext::normal(Some(mv)),
            )
        } else if reduction > 0 {
            match self.negamax(
                position,
                depth.saturating_sub(reduction),
                -window.alpha - 1,
                -window.alpha,
                ply,
                SearchContext::normal(Some(mv)),
            ) {
                Ok(Some(child)) if -child.score > window.alpha => {
                    match self.negamax(
                        position,
                        depth,
                        -window.alpha - 1,
                        -window.alpha,
                        ply,
                        SearchContext::normal(Some(mv)),
                    ) {
                        Ok(Some(child))
                            if -child.score > window.alpha && -child.score < window.beta =>
                        {
                            self.negamax(
                                position,
                                depth,
                                -window.beta,
                                -window.alpha,
                                ply,
                                SearchContext::normal(Some(mv)),
                            )
                        }
                        other => other,
                    }
                }
                other => other,
            }
        } else {
            match self.negamax(
                position,
                depth,
                -window.alpha - 1,
                -window.alpha,
                ply,
                SearchContext::normal(Some(mv)),
            ) {
                Ok(Some(child)) if -child.score > window.alpha && -child.score < window.beta => {
                    self.negamax(
                        position,
                        depth,
                        -window.beta,
                        -window.alpha,
                        ply,
                        SearchContext::normal(Some(mv)),
                    )
                }
                other => other,
            }
        };
        self.repetition_keys.pop();
        position.unmake_move(undo);
        result
    }

    fn negamax(
        &mut self,
        position: &mut Position,
        depth: u8,
        mut alpha: i32,
        beta: i32,
        ply: u8,
        context: SearchContext,
    ) -> Result<Option<NodeResult>, SearchError> {
        let SearchContext {
            allow_null_move,
            allow_singular_extensions,
            previous_move,
            excluded_move,
        } = context;
        if self.should_stop() {
            return Ok(None);
        }
        if self.is_repetition(position)? {
            return Ok(Some(NodeResult {
                score: 0,
                pv: Vec::new(),
                repetition_dependent: true,
            }));
        }
        if depth == 0 {
            return self.quiescence(position, alpha, beta, ply, 0);
        }
        if !self.visit_node() {
            return Ok(None);
        }

        let tt_entry = if excluded_move.is_none() && position.halfmove_clock < 100 {
            self.probe_transposition_table(position)
        } else {
            None
        };
        let is_pv_node = beta - alpha > 1;
        if let Some(entry) = tt_entry.filter(|entry| entry.depth >= depth) {
            let score = score_from_transposition_table(entry.score, ply);
            let cutoff = match entry.bound {
                TranspositionBound::Exact => !is_pv_node,
                TranspositionBound::Lower => score >= beta,
                TranspositionBound::Upper => score <= alpha,
            };
            if cutoff {
                return Ok(Some(NodeResult {
                    score,
                    pv: entry.best_move.into_iter().collect(),
                    repetition_dependent: false,
                }));
            }
        }
        let original_alpha = alpha;

        let checked = in_check(position);
        let mut moves = generate_legal_moves(position)?;
        if moves.is_empty() {
            let score = if checked {
                -MATE_SCORE + i32::from(ply)
            } else {
                0
            };
            return Ok(Some(NodeResult {
                score,
                pv: Vec::new(),
                repetition_dependent: false,
            }));
        }
        if let Some(excluded_move) = excluded_move {
            moves.retain(|mv| *mv != excluded_move);
            if moves.is_empty() {
                return Ok(Some(NodeResult {
                    score: -INFINITY,
                    pv: Vec::new(),
                    repetition_dependent: false,
                }));
            }
        }
        if position.halfmove_clock >= 100 {
            return Ok(Some(NodeResult {
                score: 0,
                pv: Vec::new(),
                repetition_dependent: false,
            }));
        }

        let can_static_prune = !is_pv_node
            && excluded_move.is_none()
            && !checked
            && position.halfmove_clock < NULL_MOVE_CLOCK_LIMIT
            && has_non_pawn_material(position, position.side_to_move())
            && alpha > -MATE_SCORE + MAX_SEARCH_PLY
            && beta < MATE_SCORE - MAX_SEARCH_PLY;
        let mut repetition_dependent = false;
        let static_eval = if can_static_prune && depth <= REVERSE_FUTILITY_MAX_DEPTH {
            Some(evaluate(position))
        } else {
            None
        };
        if let Some(static_eval) = static_eval {
            let reverse_futility_margin =
                self.limits.tuning.reverse_futility_margin * i32::from(depth);
            if depth <= REVERSE_FUTILITY_MAX_DEPTH && static_eval - reverse_futility_margin >= beta
            {
                return Ok(Some(NodeResult {
                    score: static_eval,
                    pv: Vec::new(),
                    repetition_dependent: false,
                }));
            }
            if depth <= RAZORING_MAX_DEPTH
                && static_eval + self.limits.tuning.razoring_margin * i32::from(depth) <= alpha
            {
                let Some(razor_result) = self.quiescence(position, alpha, beta, ply, 0)? else {
                    return Ok(None);
                };
                repetition_dependent |= razor_result.repetition_dependent;
                if razor_result.score <= alpha {
                    return Ok(Some(razor_result));
                }
            }
        }

        if allow_null_move
            && depth >= NULL_MOVE_MIN_DEPTH
            && !is_pv_node
            && !checked
            && position.halfmove_clock < NULL_MOVE_CLOCK_LIMIT
            && beta > -MATE_SCORE + MAX_SEARCH_PLY
            && beta < MATE_SCORE - MAX_SEARCH_PLY
            && has_non_pawn_material(position, position.side_to_move())
        {
            let reduction = self.limits.tuning.null_move_base_reduction + depth / 4;
            let undo = position.make_null_move();
            self.repetition_keys.push(None);
            let null_result = self.negamax(
                position,
                depth.saturating_sub(reduction + 1),
                -beta,
                -beta + 1,
                ply + 1,
                SearchContext::null(),
            );
            self.repetition_keys.pop();
            position.unmake_null_move(undo);
            let Some(null_result) = null_result? else {
                return Ok(None);
            };
            let score = -null_result.score;
            if score >= beta {
                if !null_result.repetition_dependent {
                    self.store_transposition_table(
                        position,
                        depth,
                        score,
                        TranspositionBound::Lower,
                        None,
                        ply,
                    );
                }
                return Ok(Some(NodeResult {
                    score,
                    pv: Vec::new(),
                    repetition_dependent: null_result.repetition_dependent,
                }));
            }
        }

        let singular_move = if allow_singular_extensions && !checked && depth >= 6 {
            if let Some(entry) = tt_entry.filter(|entry| {
                entry.depth >= depth.saturating_sub(3)
                    && matches!(
                        entry.bound,
                        TranspositionBound::Lower | TranspositionBound::Exact
                    )
            }) {
                if let Some(candidate) = entry.best_move {
                    let tt_score = score_from_transposition_table(entry.score, ply);
                    if tt_score.abs() < MATE_SCORE - MAX_SEARCH_PLY {
                        let singular_beta = tt_score - (10 + 2 * i32::from(depth));
                        let Some(verification) = self.negamax(
                            position,
                            depth.saturating_sub(1) / 2,
                            singular_beta - 1,
                            singular_beta,
                            ply,
                            SearchContext::singular_verification(previous_move, candidate),
                        )?
                        else {
                            return Ok(None);
                        };
                        repetition_dependent |= verification.repetition_dependent;
                        (verification.score < singular_beta).then_some(candidate)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        let preferred_move = self
            .previous_pv
            .get(usize::from(ply))
            .copied()
            .or_else(|| tt_entry.and_then(|entry| entry.best_move));
        let counter_move = self.counter_move_for(previous_move);
        self.order_moves(position, &mut moves, ply, preferred_move, counter_move);
        let mut best = NodeResult {
            score: -INFINITY,
            pv: Vec::new(),
            repetition_dependent: false,
        };

        for (move_number, mv) in moves.into_iter().enumerate() {
            if self.should_stop() {
                return Ok(None);
            }

            let first_move = best.pv.is_empty();
            let extension = u8::from(checked && ply < MAX_DEPTH)
                + u8::from(singular_move == Some(mv) && ply < MAX_DEPTH);
            let history_index = move_index(mv);
            let is_killer = self
                .killers
                .get(usize::from(ply))
                .is_some_and(|killers| killers.contains(&Some(mv)));
            if move_number > 0
                && !best.pv.is_empty()
                && can_static_prune
                && depth <= RAZORING_MAX_DEPTH
                && !is_tactical_move(position, mv)
                && preferred_move != Some(mv)
                && !is_killer
                && self.history_scores[history_index] < MAX_HISTORY_SCORE / 4
                && static_eval
                    .is_some_and(|evaluation| evaluation + 100 + 100 * i32::from(depth) <= alpha)
            {
                continue;
            }
            let reduction =
                if !checked && !is_tactical_move(position, mv) && preferred_move != Some(mv) {
                    self.late_move_reduction(mv, ply, move_number, depth)
                } else {
                    0
                };
            let Some(child) = self.search_child(
                position,
                mv,
                ChildSearch {
                    depth: depth.saturating_sub(1).saturating_add(extension),
                    window: SearchWindow { alpha, beta },
                    ply: ply + 1,
                    is_first_move: first_move,
                    reduction,
                },
            )?
            else {
                return Ok(None);
            };
            repetition_dependent |= child.repetition_dependent;
            let score = -child.score;

            if score > best.score {
                best.score = score;
                best.pv.clear();
                best.pv.push(mv);
                best.pv.extend(child.pv);
            }
            alpha = alpha.max(score);
            if alpha >= beta {
                self.record_quiet_cutoff(position, mv, ply, depth, previous_move);
                break;
            }
        }

        let bound = if best.score <= original_alpha {
            TranspositionBound::Upper
        } else if best.score >= beta {
            TranspositionBound::Lower
        } else {
            TranspositionBound::Exact
        };
        best.repetition_dependent = repetition_dependent;
        if excluded_move.is_none() && !repetition_dependent {
            self.store_transposition_table(
                position,
                depth,
                best.score,
                bound,
                best.pv.first().copied(),
                ply,
            );
        }

        Ok(Some(best))
    }

    fn quiescence(
        &mut self,
        position: &mut Position,
        mut alpha: i32,
        beta: i32,
        ply: u8,
        quiescence_ply: u8,
    ) -> Result<Option<NodeResult>, SearchError> {
        if self.should_stop() {
            return Ok(None);
        }
        if self.is_repetition(position)? {
            return Ok(Some(NodeResult {
                score: 0,
                pv: Vec::new(),
                repetition_dependent: true,
            }));
        }
        if !self.visit_node() {
            return Ok(None);
        }

        let checked = in_check(position);
        let (mut moves, has_legal_moves) = if checked || quiescence_ply < MAX_QUIESCENCE_CHECK_PLY {
            let moves = generate_legal_moves(position)?;
            let has_legal_moves = !moves.is_empty();
            (moves, has_legal_moves)
        } else {
            generate_legal_tactical_moves(position)?
        };
        if !has_legal_moves {
            let score = if checked {
                -MATE_SCORE + i32::from(ply)
            } else {
                0
            };
            return Ok(Some(NodeResult {
                score,
                pv: Vec::new(),
                repetition_dependent: false,
            }));
        }
        if position.halfmove_clock >= 100 {
            return Ok(Some(NodeResult {
                score: 0,
                pv: Vec::new(),
                repetition_dependent: false,
            }));
        }
        if quiescence_ply >= MAX_QUIESCENCE_PLY {
            return Ok(Some(NodeResult {
                score: evaluate(position),
                pv: Vec::new(),
                repetition_dependent: false,
            }));
        }

        let stand_pat = if checked {
            -INFINITY
        } else {
            evaluate(position)
        };
        if !checked {
            if stand_pat >= beta {
                return Ok(Some(NodeResult {
                    score: stand_pat,
                    pv: Vec::new(),
                    repetition_dependent: false,
                }));
            }
            alpha = alpha.max(stand_pat);
            if quiescence_ply < MAX_QUIESCENCE_CHECK_PLY {
                let mut forcing_count = 0;
                for candidate_index in 0..moves.len() {
                    let mv = moves[candidate_index];
                    let is_forcing = if is_tactical_move(position, mv) {
                        true
                    } else {
                        let undo = position.make_move(mv)?;
                        let gives_check = in_check(position);
                        position.unmake_move(undo);
                        gives_check
                    };
                    if is_forcing {
                        moves[forcing_count] = mv;
                        forcing_count += 1;
                    }
                }
                moves.truncate(forcing_count);
            }
            if moves.is_empty() {
                return Ok(Some(NodeResult {
                    score: stand_pat,
                    pv: Vec::new(),
                    repetition_dependent: false,
                }));
            }
        }

        let preferred_move = self.previous_pv.get(usize::from(ply)).copied();
        self.order_moves(position, &mut moves, ply, preferred_move, None);
        let mut best = NodeResult {
            score: stand_pat,
            pv: Vec::new(),
            repetition_dependent: false,
        };

        for mv in moves {
            if self.should_stop() {
                return Ok(None);
            }

            let undo = position.make_move(mv)?;
            let key = match repetition_key(position) {
                Ok(key) => key,
                Err(error) => {
                    position.unmake_move(undo);
                    return Err(error);
                }
            };
            self.repetition_keys.push(Some(key));
            let child = self.quiescence(position, -beta, -alpha, ply + 1, quiescence_ply + 1);
            self.repetition_keys.pop();
            position.unmake_move(undo);
            let Some(child) = child? else {
                return Ok(None);
            };
            best.repetition_dependent |= child.repetition_dependent;
            let score = -child.score;

            if score > best.score {
                best.score = score;
                best.pv.clear();
                best.pv.push(mv);
                best.pv.extend(child.pv);
            }
            alpha = alpha.max(score);
            if alpha >= beta {
                break;
            }
        }

        Ok(Some(best))
    }
}

fn score_to_transposition_table(score: i32, ply: u8) -> i32 {
    let ply = i32::from(ply);
    if score >= MATE_SCORE - MAX_SEARCH_PLY {
        score + ply
    } else if score <= -MATE_SCORE + MAX_SEARCH_PLY {
        score - ply
    } else {
        score
    }
}

fn score_from_transposition_table(score: i32, ply: u8) -> i32 {
    let ply = i32::from(ply);
    if score >= MATE_SCORE - MAX_SEARCH_PLY {
        score - ply
    } else if score <= -MATE_SCORE + MAX_SEARCH_PLY {
        score + ply
    } else {
        score
    }
}

pub(crate) fn repetition_key(position: &mut Position) -> Result<u64, SearchError> {
    let Some(en_passant_square) = position.en_passant_square() else {
        return Ok(position.zobrist_key());
    };
    let has_legal_en_passant_capture = generate_legal_moves(position)?.into_iter().any(|mv| {
        mv.to == en_passant_square
            && position
                .piece_at(mv.from)
                .is_some_and(|(_, piece)| piece == PieceKind::Pawn)
    });

    Ok(if has_legal_en_passant_capture {
        position.zobrist_key()
    } else {
        position.zobrist_key_without_en_passant()
    })
}

fn is_threefold_repetition(history: &[Option<u64>], current_key: u64, halfmove_clock: u32) -> bool {
    let since_null = history
        .iter()
        .rposition(Option::is_none)
        .map_or(0, |index| index + 1);
    let reversible_plies = usize::try_from(halfmove_clock).unwrap_or(usize::MAX);
    let start = history
        .len()
        .saturating_sub(reversible_plies.saturating_add(1))
        .max(since_null);
    let key = Some(current_key);
    history[start..]
        .iter()
        .filter(|candidate| **candidate == key)
        .count()
        >= 3
}

fn in_check(position: &Position) -> bool {
    let side = position.side_to_move();
    position
        .king_square(side)
        .is_some_and(|square| is_square_attacked(position, square, side.opposite()))
}

fn move_index(mv: Move) -> usize {
    usize::from(mv.from) * 64 + usize::from(mv.to)
}

fn is_tactical_move(position: &Position, mv: Move) -> bool {
    mv.promotion.is_some()
        || position.piece_at(mv.to).is_some()
        || (position.en_passant_square() == Some(mv.to)
            && position
                .piece_at(mv.from)
                .is_some_and(|(_, kind)| kind == PieceKind::Pawn))
}

fn has_non_pawn_material(position: &Position, color: Color) -> bool {
    [
        PieceKind::Knight,
        PieceKind::Bishop,
        PieceKind::Rook,
        PieceKind::Queen,
    ]
    .into_iter()
    .any(|kind| position.bitboard(color, kind) != 0)
}

const fn piece_value(kind: PieceKind) -> i32 {
    match kind {
        PieceKind::Pawn => 100,
        PieceKind::Knight => 320,
        PieceKind::Bishop => 330,
        PieceKind::Rook => 500,
        PieceKind::Queen => 900,
        PieceKind::King => 20_000,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    use crate::{
        board::{Color, Position},
        search::search,
    };

    use super::{
        is_threefold_repetition, repetition_key, search_with_tablebases, SearchContext,
        SearchLimits, SearchWindow, Searcher, TranspositionBound, INFINITY, MATE_SCORE,
    };

    #[test]
    fn repetition_requires_three_occurrences_within_the_reversible_window() {
        let position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 4 3").unwrap();
        let key = position.zobrist_key();
        assert!(!is_threefold_repetition(
            &[Some(key), Some(key)],
            key,
            position.halfmove_clock
        ));
        assert!(is_threefold_repetition(
            &[Some(key), Some(key), Some(key)],
            key,
            position.halfmove_clock
        ));
        assert!(!is_threefold_repetition(
            &[Some(key), Some(key), None, Some(key), Some(key)],
            key,
            position.halfmove_clock
        ));
        let recent_position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 2 2").unwrap();
        let recent_key = recent_position.zobrist_key();
        assert!(!is_threefold_repetition(
            &[
                Some(recent_key),
                Some(recent_key),
                Some(recent_key ^ 1),
                Some(recent_key)
            ],
            recent_key,
            recent_position.halfmove_clock
        ));
        let fresh_position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let fresh_key = fresh_position.zobrist_key();
        assert!(!is_threefold_repetition(
            &[Some(fresh_key), Some(fresh_key), Some(fresh_key)],
            fresh_key,
            fresh_position.halfmove_clock
        ));
    }

    #[test]
    fn repetition_key_ignores_unusable_en_passant_rights_only() {
        let mut no_en_passant = Position::from_fen("4k3/8/8/4p3/8/8/8/4K3 w - - 0 2").unwrap();
        let mut unusable_en_passant =
            Position::from_fen("4k3/8/8/4p3/8/8/8/4K3 w - e6 0 2").unwrap();
        assert_eq!(
            repetition_key(&mut no_en_passant).unwrap(),
            repetition_key(&mut unusable_en_passant).unwrap()
        );

        let mut usable_en_passant =
            Position::from_fen("4k3/8/8/3Pp3/8/8/8/4K3 w - e6 0 2").unwrap();
        let mut no_en_passant_capture =
            Position::from_fen("4k3/8/8/3Pp3/8/8/8/4K3 w - - 0 2").unwrap();
        assert_ne!(
            repetition_key(&mut usable_en_passant).unwrap(),
            repetition_key(&mut no_en_passant_capture).unwrap()
        );
    }

    #[test]
    fn recorded_threefold_repetition_returns_a_draw_without_searching() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 8 5").unwrap();
        let key = position.zobrist_key();
        let result = search_with_tablebases(
            &mut position,
            SearchLimits {
                depth: Some(3),
                ..SearchLimits::default()
            },
            &AtomicBool::new(false),
            None,
            &[key, key, key],
            |_| {},
        )
        .unwrap();

        assert_eq!(result.score, 0);
        assert_eq!(result.nodes, 0);
        assert!(result.best_move.is_some());
    }

    #[test]
    fn repetition_dependent_searches_are_not_stored_in_the_transposition_table() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 2 2").unwrap();
        let original = position.clone();
        let root_key = repetition_key(&mut position).unwrap();
        let mv = crate::movegen::generate_legal_moves(&mut position)
            .unwrap()
            .into_iter()
            .find(|mv| move_to_uci(*mv) == "g1f3")
            .unwrap();
        let mut child_position = position.clone();
        child_position.make_move(mv).unwrap();
        let repeated_key = repetition_key(&mut child_position).unwrap();
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);
        searcher.repetition_keys = vec![Some(repeated_key), Some(repeated_key), Some(root_key)];

        let result = searcher
            .negamax(
                &mut position,
                1,
                -INFINITY,
                INFINITY,
                0,
                SearchContext::normal(None),
            )
            .unwrap()
            .unwrap();

        assert!(result.repetition_dependent);
        assert!(searcher.probe_transposition_table(&position).is_none());
        assert_eq!(
            searcher.repetition_keys,
            vec![Some(repeated_key), Some(repeated_key), Some(root_key)]
        );
        assert_eq!(position, original);
    }

    #[test]
    fn finds_mate_in_one() {
        let mut position = Position::from_fen("7k/8/5KQ1/8/8/8/8/8 w - - 0 1").unwrap();
        let result = search(
            &mut position,
            SearchLimits {
                depth: Some(1),
                ..SearchLimits::default()
            },
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();

        assert_eq!(result.score, 29_999);
        assert_eq!(result.best_move.map(move_to_uci), Some("g6g7".to_owned()));
    }

    #[test]
    fn lazy_smp_returns_a_legal_move_and_respects_the_shared_node_limit() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let original = position.clone();
        let legal_moves = crate::movegen::generate_legal_moves(&mut position).unwrap();
        let result = search(
            &mut position,
            SearchLimits {
                nodes: Some(200),
                threads: 4,
                ..SearchLimits::default()
            },
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();

        assert!(result.nodes <= 200);
        assert!(result.nodes > 0);
        assert!(result
            .best_move
            .is_some_and(|best_move| legal_moves.contains(&best_move)));
        assert_eq!(position, original);
    }

    #[test]
    fn soft_deadline_stops_after_a_completed_stable_iteration() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let result = search(
            &mut position,
            SearchLimits {
                depth: Some(5),
                soft_deadline: Some(Instant::now() - Duration::from_millis(1)),
                deadline: Instant::now().checked_add(Duration::from_secs(2)),
                ..SearchLimits::default()
            },
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();

        assert_eq!(result.depth, 1);
    }

    #[test]
    fn soft_deadline_extends_when_the_score_changes_sharply() {
        let mut position = Position::from_fen("7k/8/5KQ1/8/8/8/8/8 w - - 0 1").unwrap();
        let started = Instant::now();
        let result = search(
            &mut position,
            SearchLimits {
                depth: Some(4),
                soft_deadline: Some(started - Duration::from_millis(1)),
                deadline: started.checked_add(Duration::from_secs(1)),
                ..SearchLimits::default()
            },
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();

        assert!(result.depth >= 2);
    }

    #[test]
    fn reports_a_fallback_move_when_search_budget_is_exhausted() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let mut reported = Vec::new();
        let result = search(
            &mut position,
            SearchLimits {
                nodes: Some(0),
                ..SearchLimits::default()
            },
            &AtomicBool::new(false),
            |info| reported.push(info),
        )
        .unwrap();

        assert_eq!(result.depth, 0);
        assert!(result.best_move.is_some());
        assert_eq!(reported.first().map(|info| info.depth), Some(0));
    }

    #[test]
    fn principal_variation_search_preserves_the_depth_three_result() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let original = position.clone();
        let mut principal_variation = Vec::new();
        let result = search(
            &mut position,
            SearchLimits {
                depth: Some(3),
                ..SearchLimits::default()
            },
            &AtomicBool::new(false),
            |info| {
                if info.depth == 3 {
                    principal_variation = info.pv;
                }
            },
        )
        .unwrap();

        assert_eq!(result.score, 40);
        assert_eq!(result.best_move.map(move_to_uci), Some("b1c3".to_owned()));
        assert_eq!(principal_variation.len(), 3);
        assert!(result.nodes < 1_956);
        assert_eq!(position, original);
    }

    #[test]
    fn aspiration_windows_research_fail_low_and_fail_high() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let original = position.clone();
        let legal_moves = crate::movegen::generate_legal_moves(&mut position).unwrap();
        let stop = AtomicBool::new(false);
        let mut searcher = Searcher {
            limits: SearchLimits::default(),
            stop: &stop,
            cancel: &stop,
            shared_nodes: None,
            start: Instant::now(),
            nodes: 0,
            previous_pv: Vec::new(),
            transposition_table: vec![None; super::TRANSPOSITION_TABLE_SIZE],
            shared_table: None,
            repetition_keys: Vec::new(),
            killers: [[None; 2]; super::SEARCH_PLY_COUNT],
            history_scores: [0; 64 * 64],
            counter_moves: [None; 64 * 64],
        };
        let full_window_result = searcher
            .search_root(
                &mut position,
                &legal_moves,
                3,
                None,
                SearchWindow {
                    alpha: -INFINITY,
                    beta: INFINITY,
                },
            )
            .unwrap()
            .unwrap();

        for previous_score in [1_000, -1_000] {
            let result = searcher
                .search_root_with_aspiration(&mut position, &legal_moves, 3, None, previous_score)
                .unwrap()
                .unwrap();

            assert_eq!(result.score, full_window_result.score);
            assert_eq!(result.pv, full_window_result.pv);
        }
        assert_eq!(position, original);
    }

    #[test]
    fn quiescence_searches_captures_at_leaf_nodes() {
        let mut position = Position::from_fen("7k/8/8/8/8/4q3/4R3/7K w - - 0 1").unwrap();
        let original = position.clone();
        let stand_pat = crate::eval::evaluate(&position);
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);

        let result = searcher
            .quiescence(&mut position, -INFINITY, INFINITY, 0, 0)
            .unwrap()
            .unwrap();

        assert!(result.score > stand_pat);
        assert_eq!(
            result.pv.first().copied().map(move_to_uci),
            Some("e2e3".to_owned())
        );
        assert_eq!(position, original);
    }

    #[test]
    fn quiescence_distinguishes_quiet_positions_from_stalemate() {
        let mut quiet = Position::from_fen("4k3/8/8/8/8/8/8/R3K3 b - - 0 1").unwrap();
        let quiet_before = quiet.clone();
        let quiet_score = crate::eval::evaluate(&quiet);
        assert_ne!(quiet_score, 0);
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);
        let quiet_result = searcher
            .quiescence(&mut quiet, -INFINITY, INFINITY, 1, 1)
            .unwrap()
            .unwrap();
        assert_eq!(quiet_result.score, quiet_score);
        assert!(quiet_result.pv.is_empty());
        assert_eq!(quiet, quiet_before);

        let mut stalemate = Position::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        let stalemate_before = stalemate.clone();
        let stalemate_result = searcher
            .quiescence(&mut stalemate, -INFINITY, INFINITY, 1, 1)
            .unwrap()
            .unwrap();
        assert_eq!(stalemate_result.score, 0);
        assert_eq!(stalemate, stalemate_before);
    }

    #[test]
    fn quiescence_searches_quiet_mating_checks_at_leaf_nodes() {
        let mut position = Position::from_fen("8/8/8/8/8/5kq1/8/7K b - - 0 1").unwrap();
        let original = position.clone();
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);

        let result = searcher
            .quiescence(&mut position, -INFINITY, INFINITY, 0, 0)
            .unwrap()
            .unwrap();

        assert!(result.score >= MATE_SCORE - 2);
        assert_eq!(
            result.pv.first().copied().map(move_to_uci),
            Some("g3g2".to_owned())
        );
        assert_eq!(position, original);
    }

    #[test]
    fn bounded_search_avoids_the_quiet_check_blunder_from_benchmark() {
        let mut position = Position::from_fen(
            "r2q1knr/1p3pp1/p3p1b1/2bpP2p/P2N2P1/3P4/1P2NP1P/R1BQK2R w KQ - 0 10",
        )
        .unwrap();
        let original = position.clone();
        let stop = AtomicBool::new(false);

        let result = search(
            &mut position,
            SearchLimits {
                nodes: Some(2_000),
                ..SearchLimits::default()
            },
            &stop,
            |_| {},
        )
        .unwrap();

        assert_ne!(result.best_move.map(move_to_uci), Some("f2f3".to_owned()));
        assert_eq!(position, original);
    }

    #[test]
    fn quiescence_searches_evasions_when_in_check() {
        let mut position = Position::from_fen("4r2k/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let original = position.clone();
        assert!(super::in_check(&position));
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);

        let result = searcher
            .quiescence(&mut position, -INFINITY, INFINITY, 0, 0)
            .unwrap()
            .unwrap();

        let evasion = result
            .pv
            .first()
            .copied()
            .expect("check requires an evasion");
        let mut after_evasion = original.clone();
        after_evasion.make_move(evasion).unwrap();
        assert!(!super::in_check(&after_evasion));
        assert_eq!(position, original);
    }

    #[test]
    fn transposition_table_reuses_matching_bound_cutoffs() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let original = position.clone();
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);

        let first = searcher
            .negamax(
                &mut position,
                3,
                0,
                1,
                0,
                super::SearchContext::normal(None),
            )
            .unwrap()
            .unwrap();
        let nodes_after_first_search = searcher.nodes;
        let second = searcher
            .negamax(
                &mut position,
                3,
                0,
                1,
                0,
                super::SearchContext::normal(None),
            )
            .unwrap()
            .unwrap();

        assert_eq!(second.score, first.score);
        assert_eq!(second.pv.first(), first.pv.first());
        assert_eq!(searcher.nodes, nodes_after_first_search + 1);
        assert_eq!(position, original);
    }

    #[test]
    fn singular_verification_excludes_the_hash_move_without_replacing_its_entry() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let original = position.clone();
        let hash_move = crate::board::Move::new(12, 28);
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);
        searcher.store_transposition_table(
            &position,
            6,
            20,
            TranspositionBound::Exact,
            Some(hash_move),
            0,
        );

        let result = searcher
            .negamax(
                &mut position,
                1,
                -INFINITY,
                INFINITY,
                0,
                super::SearchContext::singular_verification(None, hash_move),
            )
            .unwrap()
            .unwrap();

        assert_ne!(result.pv.first(), Some(&hash_move));
        assert_eq!(
            searcher
                .probe_transposition_table(&position)
                .and_then(|entry| entry.best_move),
            Some(hash_move)
        );
        assert_eq!(position, original);
    }

    #[test]
    fn transposition_table_distinguishes_the_fifty_move_clock() {
        let position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let other_clock =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 99 1")
                .unwrap();
        assert_eq!(position.zobrist_key(), other_clock.zobrist_key());
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);
        searcher.store_transposition_table(&position, 4, 125, TranspositionBound::Exact, None, 0);

        assert!(searcher.probe_transposition_table(&position).is_some());
        assert!(searcher.probe_transposition_table(&other_clock).is_none());
    }

    #[test]
    fn transposition_table_normalizes_mate_scores_by_ply() {
        assert_eq!(
            super::score_from_transposition_table(
                super::score_to_transposition_table(MATE_SCORE - 5, 5),
                2
            ),
            MATE_SCORE - 2
        );
        assert_eq!(
            super::score_from_transposition_table(
                super::score_to_transposition_table(-MATE_SCORE + 5, 5),
                2
            ),
            -MATE_SCORE + 2
        );
        assert_eq!(
            super::score_from_transposition_table(
                super::score_to_transposition_table(MATE_SCORE - 96, 96),
                32
            ),
            MATE_SCORE - 32
        );
        assert_eq!(
            super::score_from_transposition_table(
                super::score_to_transposition_table(-MATE_SCORE + 96, 96),
                32
            ),
            -MATE_SCORE + 32
        );
    }

    #[test]
    fn move_ordering_prioritizes_killers_and_history_scores() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let quiet_move = crate::board::Move::new(12, 28);
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);
        searcher.record_quiet_cutoff(&position, quiet_move, 0, 4, None);

        let mut killer_moves = crate::movegen::generate_legal_moves(&mut position).unwrap();
        searcher.order_moves(&position, &mut killer_moves, 0, None, None);
        assert_eq!(killer_moves.first(), Some(&quiet_move));

        let mut history_moves = crate::movegen::generate_legal_moves(&mut position).unwrap();
        searcher.order_moves(&position, &mut history_moves, 1, None, None);
        assert_eq!(history_moves.first(), Some(&quiet_move));
    }

    #[test]
    fn move_ordering_prioritizes_the_counter_move_for_the_previous_move() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let previous_move = crate::board::Move::new(12, 28);
        let counter_move = crate::board::Move::new(6, 21);
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);
        searcher.counter_moves[super::move_index(previous_move)] = Some(counter_move);

        let mut moves = crate::movegen::generate_legal_moves(&mut position).unwrap();
        searcher.order_moves(
            &position,
            &mut moves,
            0,
            None,
            searcher.counter_move_for(Some(previous_move)),
        );

        assert_eq!(moves.first(), Some(&counter_move));
    }

    #[test]
    fn late_move_reduction_is_deeper_for_later_unpromising_moves() {
        let position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let quiet_move = crate::board::Move::new(12, 28);
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);

        assert_eq!(searcher.late_move_reduction(quiet_move, 4, 2, 6), 0);
        assert_eq!(searcher.late_move_reduction(quiet_move, 4, 3, 3), 1);
        assert_eq!(searcher.late_move_reduction(quiet_move, 4, 6, 6), 2);

        searcher.limits.tuning.lmr_deep_reduction = 3;
        assert_eq!(searcher.late_move_reduction(quiet_move, 4, 6, 6), 3);
        searcher.limits.tuning.lmr_deep_reduction = 2;
        searcher.record_quiet_cutoff(&position, quiet_move, 4, 6, None);
        assert_eq!(searcher.late_move_reduction(quiet_move, 4, 6, 6), 0);
    }

    #[test]
    fn null_move_pruning_cuts_off_a_winning_non_pv_node() {
        let mut position = Position::from_fen("8/7k/8/8/8/8/8/Q3K3 w - - 0 1").unwrap();
        let original = position.clone();
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);

        let result = searcher
            .negamax(
                &mut position,
                3,
                0,
                1,
                0,
                super::SearchContext::normal(None),
            )
            .unwrap()
            .unwrap();

        assert!(result.score >= 1);
        assert!(result.pv.is_empty());
        assert!(searcher.nodes <= 2);
        assert_eq!(position, original);
    }

    #[test]
    fn null_move_clears_en_passant_and_restores_position_hash() {
        let mut position =
            Position::from_fen("rnbqkbnr/pppp1ppp/8/4p3/8/8/PPPPPPPP/RNBQKBNR w KQkq e6 0 2")
                .unwrap();
        let original = position.clone();

        let undo = position.make_null_move();
        assert_eq!(position.side_to_move(), Color::Black);
        assert_eq!(position.en_passant_square(), None);
        assert_eq!(position.zobrist_key(), position.recompute_zobrist_key());

        position.unmake_null_move(undo);
        assert_eq!(position, original);
    }

    #[test]
    fn reverse_futility_prunes_a_clear_non_pv_winning_position() {
        let mut position = Position::from_fen("8/7k/8/8/8/8/8/Q3K3 w - - 0 1").unwrap();
        let original = position.clone();
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);

        let result = searcher
            .negamax(
                &mut position,
                2,
                0,
                1,
                0,
                super::SearchContext::normal(None),
            )
            .unwrap()
            .unwrap();

        assert!(result.score >= 1);
        assert!(result.pv.is_empty());
        assert_eq!(searcher.nodes, 1);
        assert_eq!(position, original);
    }

    #[test]
    fn razoring_confirms_a_severely_losing_leaf_with_quiescence() {
        let mut position = Position::from_fen("k7/7q/8/8/8/8/8/1N2K3 w - - 0 1").unwrap();
        let original = position.clone();
        let stop = AtomicBool::new(false);
        let mut searcher = test_searcher(&stop);

        let result = searcher
            .negamax(
                &mut position,
                2,
                0,
                1,
                0,
                super::SearchContext::normal(None),
            )
            .unwrap()
            .unwrap();

        assert!(result.score <= 0);
        assert_eq!(searcher.nodes, 2);
        assert_eq!(position, original);
    }

    fn test_searcher(stop: &AtomicBool) -> Searcher<'_> {
        Searcher {
            limits: SearchLimits::default(),
            stop,
            cancel: stop,
            shared_nodes: None,
            start: Instant::now(),
            nodes: 0,
            previous_pv: Vec::new(),
            transposition_table: vec![None; super::TRANSPOSITION_TABLE_SIZE],
            shared_table: None,
            repetition_keys: Vec::new(),
            killers: [[None; 2]; super::SEARCH_PLY_COUNT],
            history_scores: [0; 64 * 64],
            counter_moves: [None; 64 * 64],
        }
    }

    fn move_to_uci(mv: crate::board::Move) -> String {
        let mut text = format!("{}{}", square_to_text(mv.from), square_to_text(mv.to));
        if let Some(promotion) = mv.promotion {
            text.push(match promotion {
                PieceKind::Knight => 'n',
                PieceKind::Bishop => 'b',
                PieceKind::Rook => 'r',
                PieceKind::Queen => 'q',
                PieceKind::Pawn | PieceKind::King => unreachable!(),
            });
        }
        text
    }

    fn square_to_text(square: u8) -> String {
        format!(
            "{}{}",
            char::from(b'a' + square % 8),
            char::from(b'1' + square / 8)
        )
    }

    use crate::board::PieceKind;
}
