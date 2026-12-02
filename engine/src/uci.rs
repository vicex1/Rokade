use std::{
    collections::VecDeque,
    io::{self, BufRead, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::{
    board::{Color, Move, PieceKind, Position},
    movegen::generate_legal_moves,
    search::{
        repetition_key, search_with_tablebases, SearchInfo, SearchLimits, SearchParameter,
        SearchResult, SearchTuning, SyzygyTablebases, MATE_SCORE,
    },
};

const STARTING_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

enum Event {
    Command(String),
    InputClosed,
    InputError(String),
    SearchInfo(SearchInfo),
    SearchDone(Result<SearchResult, String>),
}

struct SearchTask {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
    bounded: bool,
}

struct Protocol {
    sender: Sender<Event>,
    receiver: Receiver<Event>,
    position: Position,
    repetition_history: Vec<u64>,
    search: Option<SearchTask>,
    threads: usize,
    tuning: SearchTuning,
    tablebases: Option<Arc<SyzygyTablebases>>,
    deferred_commands: VecDeque<String>,
    quitting: bool,
}

pub fn run() -> io::Result<()> {
    let (sender, receiver) = mpsc::channel();
    let input_sender = sender.clone();

    thread::Builder::new()
        .name("uci-input".to_owned())
        .spawn(move || {
            for line in io::stdin().lock().lines() {
                match line {
                    Ok(line) => {
                        if input_sender.send(Event::Command(line)).is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = input_sender.send(Event::InputError(error.to_string()));
                        break;
                    }
                }
            }
            let _ = input_sender.send(Event::InputClosed);
        })?;

    let position = Position::from_fen(STARTING_FEN).expect("starting FEN is valid");
    let repetition_history = vec![position.zobrist_key()];
    let mut protocol = Protocol {
        sender,
        receiver,
        position,
        repetition_history,
        search: None,
        threads: 1,
        tuning: SearchTuning::default(),
        tablebases: None,
        deferred_commands: VecDeque::new(),
        quitting: false,
    };
    protocol.run()
}

impl Protocol {
    fn run(&mut self) -> io::Result<()> {
        loop {
            if self.quitting && self.search.is_none() {
                break;
            }
            if self.search.is_none() {
                if let Some(command) = self.deferred_commands.pop_front() {
                    self.handle_command(&command)?;
                    continue;
                }
            }

            match self.receiver.recv() {
                Ok(Event::Command(command)) => self.handle_command(&command)?,
                Ok(Event::InputClosed) => {
                    self.quitting = true;
                    self.deferred_commands.clear();
                    if self.search.as_ref().is_some_and(|search| !search.bounded) {
                        self.request_stop();
                    }
                }
                Ok(Event::InputError(error)) => {
                    write_line(&format!("info string input error: {error}"))?;
                    self.quitting = true;
                    self.deferred_commands.clear();
                    self.request_stop();
                }
                Ok(Event::SearchInfo(info)) => write_line(&format_info(&info))?,
                Ok(Event::SearchDone(result)) => self.finish_search(result)?,
                Err(_) => {
                    self.quitting = true;
                    self.request_stop();
                }
            }
        }

        Ok(())
    }

    fn handle_command(&mut self, line: &str) -> io::Result<()> {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let Some(command) = tokens.first().copied() else {
            return Ok(());
        };

        match command {
            "uci" => {
                write_line("id name Chess Engine")?;
                write_line("id author vicex1")?;
                write_line("option name Threads type spin default 1 min 1 max 64")?;
                write_line("option name SyzygyPath type string default")?;
                for parameter in [
                    SearchParameter::AspirationWindow,
                    SearchParameter::NullMoveBaseReduction,
                    SearchParameter::ReverseFutilityMargin,
                    SearchParameter::LmrDeepReduction,
                    SearchParameter::RazoringMargin,
                ] {
                    let (minimum, maximum) = parameter.bounds();
                    let default = SearchTuning::default().parameter(parameter);
                    write_line(&format!(
                        "option name {} type spin default {default} min {minimum} max {maximum}",
                        parameter.name()
                    ))?;
                }
                write_line("uciok")
            }
            "isready" => write_line("readyok"),
            "stop" => {
                self.request_stop();
                Ok(())
            }
            "quit" => {
                self.quitting = true;
                self.deferred_commands.clear();
                self.request_stop();
                Ok(())
            }
            "ucinewgame" => self.defer_while_searching(line),
            "position" | "go" => self.defer_while_searching(line),
            "setoption" => self.set_option(&tokens[1..]),
            _ => write_line(&format!("info string unsupported command: {command}")),
        }
    }

    fn defer_while_searching(&mut self, line: &str) -> io::Result<()> {
        if self.search.is_some() {
            self.request_stop();
            self.deferred_commands.push_back(line.to_owned());
            return Ok(());
        }

        self.execute_state_command(line)
    }

    fn set_option(&mut self, tokens: &[&str]) -> io::Result<()> {
        match parse_setoption(tokens) {
            Ok(UciOption::Threads(threads)) => {
                self.threads = threads;
                Ok(())
            }
            Ok(UciOption::SearchParameter(parameter, value)) => {
                match self.tuning.set_parameter(parameter, value) {
                    Ok(()) => Ok(()),
                    Err(error) => write_line(&format!("info string option error: {error}")),
                }
            }
            Ok(UciOption::SyzygyPath(None)) => {
                self.tablebases = None;
                Ok(())
            }
            Ok(UciOption::SyzygyPath(Some(path))) => match SyzygyTablebases::load(&path) {
                Ok(tablebases) => {
                    self.tablebases = Some(Arc::new(tablebases));
                    Ok(())
                }
                Err(error) => write_line(&format!("info string option error: {error}")),
            },
            Err(error) => write_line(&format!("info string option error: {error}")),
        }
    }

    fn execute_state_command(&mut self, line: &str) -> io::Result<()> {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        match tokens.first().copied() {
            Some("ucinewgame") => match repetition_key(&mut self.position) {
                Ok(key) => {
                    self.repetition_history = vec![key];
                    Ok(())
                }
                Err(error) => write_line(&format!("info string position error: {error}")),
            },
            Some("position") => match parse_position(&tokens[1..]) {
                Ok((position, repetition_history)) => {
                    self.position = position;
                    self.repetition_history = repetition_history;
                    Ok(())
                }
                Err(error) => write_line(&format!("info string position error: {error}")),
            },
            Some("go") => match parse_go(&tokens[1..], &self.position) {
                Ok(mut limits) => {
                    limits.threads = self.threads;
                    self.start_search(limits);
                    Ok(())
                }
                Err(error) => write_line(&format!("info string go error: {error}")),
            },
            _ => Ok(()),
        }
    }

    fn start_search(&mut self, mut limits: SearchLimits) {
        limits.tuning = self.tuning;
        let mut position = self.position.clone();
        let repetition_history = self.repetition_history.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let tablebases = self.tablebases.clone();
        let sender = self.sender.clone();
        let bounded = limits.depth.is_some() || limits.nodes.is_some() || limits.deadline.is_some();
        let thread = thread::spawn(move || {
            let result = search_with_tablebases(
                &mut position,
                limits,
                &worker_stop,
                tablebases.as_deref(),
                &repetition_history,
                |info| {
                    let _ = sender.send(Event::SearchInfo(info));
                },
            )
            .map_err(|error| error.to_string());
            let _ = sender.send(Event::SearchDone(result));
        });

        self.search = Some(SearchTask {
            stop,
            thread,
            bounded,
        });
    }

    fn request_stop(&self) {
        if let Some(search) = &self.search {
            search.stop.store(true, Ordering::Relaxed);
        }
    }

    fn finish_search(&mut self, result: Result<SearchResult, String>) -> io::Result<()> {
        if let Some(search) = self.search.take() {
            if search.thread.join().is_err() {
                write_line("info string search worker terminated unexpectedly")?;
                return write_line("bestmove 0000");
            }
        }

        match result {
            Ok(result) => write_line(&format!(
                "bestmove {}",
                result
                    .best_move
                    .map(move_to_uci)
                    .unwrap_or_else(|| "0000".to_owned())
            )),
            Err(error) => {
                write_line(&format!("info string search error: {error}"))?;
                write_line("bestmove 0000")
            }
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
enum UciOption {
    Threads(usize),
    SyzygyPath(Option<String>),
    SearchParameter(SearchParameter, i32),
}

fn parse_setoption(tokens: &[&str]) -> Result<UciOption, String> {
    if tokens.first() != Some(&"name") {
        return Err("expected setoption name <option> value <value>".to_owned());
    }
    let value_marker = tokens
        .iter()
        .position(|token| *token == "value")
        .ok_or_else(|| "missing setoption value marker".to_owned())?;
    let name = tokens[1..value_marker].join(" ");
    let value = tokens[value_marker + 1..].join(" ");
    if name.eq_ignore_ascii_case("threads") {
        let threads = value
            .parse::<usize>()
            .map_err(|_| "Threads must be an integer from 1 to 64".to_owned())?;
        if threads == 0 || threads > 64 || tokens.len() != value_marker + 2 {
            return Err("Threads must be an integer from 1 to 64".to_owned());
        }
        return Ok(UciOption::Threads(threads));
    }
    if name.eq_ignore_ascii_case("syzygypath") {
        return Ok(UciOption::SyzygyPath((!value.is_empty()).then_some(value)));
    }
    if let Some(parameter) = SearchParameter::from_name(&name) {
        if tokens.len() != value_marker + 2 {
            return Err(format!("{} must be an integer", parameter.name()));
        }
        let value = value
            .parse::<i32>()
            .map_err(|_| format!("{} must be an integer", parameter.name()))?;
        let (minimum, maximum) = parameter.bounds();
        if !(minimum..=maximum).contains(&value) {
            return Err(format!(
                "{} must be between {minimum} and {maximum}",
                parameter.name()
            ));
        }
        return Ok(UciOption::SearchParameter(parameter, value));
    }
    Err(format!("unsupported option: {name}"))
}

fn parse_position(tokens: &[&str]) -> Result<(Position, Vec<u64>), String> {
    let Some(kind) = tokens.first().copied() else {
        return Err("missing position type".to_owned());
    };
    let moves_marker = tokens.iter().position(|token| *token == "moves");
    let (mut position, move_start) = match kind {
        "startpos" => {
            match moves_marker {
                Some(1) => {}
                Some(_) => return Err("unexpected tokens before moves".to_owned()),
                None if tokens.len() != 1 => return Err("unexpected startpos arguments".to_owned()),
                None => {}
            }
            (
                Position::from_fen(STARTING_FEN).map_err(|error| error.to_string())?,
                moves_marker.map(|index| index + 1).unwrap_or(tokens.len()),
            )
        }
        "fen" => {
            if tokens.len() < 7 {
                return Err("FEN requires six fields".to_owned());
            }
            match moves_marker {
                Some(7) => {}
                Some(_) => return Err("unexpected tokens before moves".to_owned()),
                None if tokens.len() != 7 => return Err("unexpected FEN arguments".to_owned()),
                None => {}
            }
            let fen = tokens[1..7].join(" ");
            (
                Position::from_fen(&fen).map_err(|error| error.to_string())?,
                moves_marker.map(|index| index + 1).unwrap_or(tokens.len()),
            )
        }
        _ => return Err("expected startpos or fen".to_owned()),
    };
    let mut repetition_history =
        vec![repetition_key(&mut position).map_err(|error| error.to_string())?];

    for text in &tokens[move_start..] {
        let legal_moves = generate_legal_moves(&mut position).map_err(|error| error.to_string())?;
        let mv = legal_moves
            .into_iter()
            .find(|mv| move_to_uci(*mv) == *text)
            .ok_or_else(|| format!("illegal or malformed move: {text}"))?;
        position
            .make_move(mv)
            .map_err(|error| format!("could not apply move {text}: {error}"))?;
        repetition_history.push(repetition_key(&mut position).map_err(|error| error.to_string())?);
    }

    Ok((position, repetition_history))
}

fn parse_go(tokens: &[&str], position: &Position) -> Result<SearchLimits, String> {
    let mut depth = None;
    let mut nodes = None;
    let mut movetime = None;
    let mut white_time = None;
    let mut black_time = None;
    let mut white_increment = 0;
    let mut black_increment = 0;
    let mut moves_to_go = None;
    let mut infinite = false;
    let mut index = 0;

    while index < tokens.len() {
        let option = tokens[index];
        index += 1;
        match option {
            "infinite" => infinite = true,
            "depth" => {
                let value = take_u64(tokens, &mut index, option)?;
                depth = Some(
                    u8::try_from(value)
                        .ok()
                        .filter(|value| (1..=64).contains(value))
                        .ok_or_else(|| "depth must be between 1 and 64".to_owned())?,
                );
            }
            "nodes" => nodes = Some(take_u64(tokens, &mut index, option)?),
            "movetime" => movetime = Some(take_u64(tokens, &mut index, option)?),
            "wtime" => white_time = Some(take_u64(tokens, &mut index, option)?),
            "btime" => black_time = Some(take_u64(tokens, &mut index, option)?),
            "winc" => white_increment = take_u64(tokens, &mut index, option)?,
            "binc" => black_increment = take_u64(tokens, &mut index, option)?,
            "movestogo" => {
                let value = take_u64(tokens, &mut index, option)?;
                if value == 0 {
                    return Err("movestogo must be greater than zero".to_owned());
                }
                moves_to_go = Some(value);
            }
            _ => return Err(format!("unsupported go parameter: {option}")),
        }
    }

    let budgets = if infinite {
        None
    } else if let Some(milliseconds) = movetime {
        Some(allocate_movetime_budgets(milliseconds))
    } else {
        let (remaining, increment) = match position.side_to_move() {
            Color::White => (white_time, white_increment),
            Color::Black => (black_time, black_increment),
        };
        remaining.map(|remaining| allocate_clock_budgets(remaining, increment, moves_to_go))
    };
    let (soft_deadline, deadline) = if let Some((soft_ms, hard_ms)) = budgets {
        let now = Instant::now();
        let soft = now
            .checked_add(Duration::from_millis(soft_ms))
            .ok_or_else(|| "soft time budget is too large".to_owned())?;
        let hard = now
            .checked_add(Duration::from_millis(hard_ms))
            .ok_or_else(|| "hard time budget is too large".to_owned())?;
        (Some(soft), Some(hard))
    } else {
        (None, None)
    };

    Ok(SearchLimits {
        depth,
        nodes,
        soft_deadline,
        deadline,
        threads: 1,
        tuning: SearchTuning::default(),
    })
}

fn allocate_clock_budgets(remaining: u64, increment: u64, moves_to_go: Option<u64>) -> (u64, u64) {
    if remaining == 0 {
        return (0, 0);
    }

    let reserve = (remaining / 10).max(100).min(remaining.saturating_sub(1));
    let usable = remaining.saturating_sub(reserve);
    let moves_to_go = moves_to_go.unwrap_or(30).max(1);
    let soft = (usable / moves_to_go)
        .saturating_add(increment.saturating_mul(3) / 4)
        .max(1)
        .min(usable);
    let hard = soft.saturating_mul(3).min(usable).max(soft);
    (soft, hard)
}

fn allocate_movetime_budgets(movetime: u64) -> (u64, u64) {
    let reserve = (movetime / 20).max(1).min(movetime.saturating_sub(1));
    let hard = movetime.saturating_sub(reserve);
    (hard.saturating_mul(3) / 4, hard)
}

fn take_u64(tokens: &[&str], index: &mut usize, option: &str) -> Result<u64, String> {
    let value = tokens
        .get(*index)
        .ok_or_else(|| format!("missing value for {option}"))?
        .parse::<u64>()
        .map_err(|_| format!("invalid value for {option}"))?;
    *index += 1;
    Ok(value)
}

fn format_info(info: &SearchInfo) -> String {
    let elapsed_ms = info.elapsed.as_millis().max(1) as u64;
    let nps = info.nodes.saturating_mul(1000) / elapsed_ms;
    let score = if info.score.abs() >= MATE_SCORE - 64 {
        let distance = (MATE_SCORE - info.score.abs() + 1) / 2;
        format!("mate {}", distance * info.score.signum())
    } else {
        format!("cp {}", info.score)
    };
    let pv = info
        .pv
        .iter()
        .copied()
        .map(move_to_uci)
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "info depth {} score {} nodes {} nps {} pv {}",
        info.depth, score, info.nodes, nps, pv
    )
}

pub(crate) fn move_to_uci(mv: Move) -> String {
    let mut text = format!("{}{}", square_to_uci(mv.from), square_to_uci(mv.to));
    if let Some(promotion) = mv.promotion {
        text.push(match promotion {
            PieceKind::Knight => 'n',
            PieceKind::Bishop => 'b',
            PieceKind::Rook => 'r',
            PieceKind::Queen => 'q',
            PieceKind::Pawn | PieceKind::King => unreachable!("invalid promotion piece"),
        });
    }
    text
}

fn square_to_uci(square: u8) -> String {
    format!(
        "{}{}",
        char::from(b'a' + square % 8),
        char::from(b'1' + square / 8)
    )
}

fn write_line(line: &str) -> io::Result<()> {
    let stdout = io::stdout();
    let mut output = stdout.lock();
    writeln!(output, "{line}")?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::{
        allocate_clock_budgets, format_info, move_to_uci, parse_go, parse_position,
        parse_setoption, UciOption,
    };
    use crate::{
        board::{PieceKind, Position},
        search::{search_with_tablebases, SearchInfo, SearchLimits, SearchParameter, SearchTuning},
    };
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    #[test]
    fn tracks_threefold_history_from_uci_position_moves() {
        let (position, repetition_history) = parse_position(&[
            "startpos", "moves", "g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8",
        ])
        .unwrap();
        assert_eq!(
            position.to_fen(),
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 8 5"
        );
        assert_eq!(repetition_history.first(), repetition_history.last());
        assert_eq!(repetition_history.len(), 9);

        let mut position = position;
        let result = search_with_tablebases(
            &mut position,
            SearchLimits {
                depth: Some(3),
                ..SearchLimits::default()
            },
            &AtomicBool::new(false),
            None,
            &repetition_history,
            |_| {},
        )
        .unwrap();
        assert_eq!(result.score, 0);
        assert_eq!(result.nodes, 0);
        assert!(result.best_move.is_some());
    }

    #[test]
    fn rejects_illegal_position_moves_without_panicking() {
        assert!(parse_position(&["startpos", "moves", "e2e5"]).is_err());
    }

    #[test]
    fn parses_depth_and_clock_limits() {
        let position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let limits = parse_go(
            &[
                "depth", "6", "wtime", "60000", "btime", "60000", "winc", "500",
            ],
            &position,
        )
        .unwrap();

        assert_eq!(limits.depth, Some(6));
        assert!(limits.soft_deadline.is_some());
        assert!(limits.deadline.is_some());
        assert!(limits.soft_deadline < limits.deadline);
        assert_eq!(limits.nodes, None);
    }

    #[test]
    fn allocates_soft_and_hard_deadlines_for_movetime_and_moves_to_go() {
        let position =
            Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let fixed_time = parse_go(&["movetime", "1000"], &position).unwrap();
        assert!(fixed_time.soft_deadline < fixed_time.deadline);

        let clock = parse_go(
            &[
                "wtime",
                "60000",
                "btime",
                "60000",
                "winc",
                "500",
                "movestogo",
                "20",
            ],
            &position,
        )
        .unwrap();
        assert!(clock.soft_deadline < clock.deadline);
        assert!(parse_go(&["wtime", "60000", "movestogo", "0"], &position).is_err());
    }

    #[test]
    fn clock_budgets_preserve_safety_reserve_for_time_control_overhead() {
        for remaining in [100, 500, 1_000, 10_000] {
            let (_, hard) = allocate_clock_budgets(remaining, 100, None);
            let reserve = (remaining / 10).max(100).min(remaining - 1);
            assert!(hard <= remaining - reserve);
        }
    }

    #[test]
    fn parses_and_validates_the_threads_option() {
        assert_eq!(
            parse_setoption(&["name", "Threads", "value", "4"]),
            Ok(UciOption::Threads(4))
        );
        assert!(parse_setoption(&["name", "Threads", "value", "0"]).is_err());
        assert!(parse_setoption(&["name", "Threads", "value", "65"]).is_err());
        assert!(parse_setoption(&["name", "Hash", "value", "64"]).is_err());
    }

    #[test]
    fn parses_bounded_spsa_search_parameters() {
        assert_eq!(
            parse_setoption(&["name", "AspirationWindow", "value", "150"]),
            Ok(UciOption::SearchParameter(
                SearchParameter::AspirationWindow,
                150
            ))
        );
        assert_eq!(
            parse_setoption(&["name", "NullMoveBaseReduction", "value", "3"]),
            Ok(UciOption::SearchParameter(
                SearchParameter::NullMoveBaseReduction,
                3
            ))
        );
        assert!(parse_setoption(&["name", "RazoringMargin", "value", "999"]).is_err());
        assert!(parse_setoption(&["name", "LmrDeepReduction", "value", "two"]).is_err());

        let mut tuning = SearchTuning::default();
        tuning
            .set_parameter(SearchParameter::ReverseFutilityMargin, 120)
            .unwrap();
        assert_eq!(
            tuning.parameter(SearchParameter::ReverseFutilityMargin),
            120
        );
    }

    #[test]
    fn parses_syzygy_path_options_and_empty_path() {
        assert_eq!(
            parse_setoption(&["name", "SyzygyPath", "value", "/tmp/syzygy tables"]),
            Ok(UciOption::SyzygyPath(Some("/tmp/syzygy tables".to_owned())))
        );
        assert_eq!(
            parse_setoption(&["name", "SyzygyPath", "value"]),
            Ok(UciOption::SyzygyPath(None))
        );
    }

    #[test]
    fn formats_promotion_moves_and_search_info() {
        let promotion = crate::board::Move::new(48, 56).with_promotion(PieceKind::Queen);
        assert_eq!(move_to_uci(promotion), "a7a8q");
        assert_eq!(
            format_info(&SearchInfo {
                depth: 3,
                score: 25,
                nodes: 100,
                elapsed: Duration::from_secs(1),
                pv: vec![crate::board::Move::new(12, 28)],
            }),
            "info depth 3 score cp 25 nodes 100 nps 100 pv e2e4"
        );

        let limits = SearchLimits {
            depth: Some(3),
            ..SearchLimits::default()
        };
        assert_eq!(limits.depth, Some(3));
    }
}
