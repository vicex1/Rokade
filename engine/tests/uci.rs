use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[test]
fn uci_process_searches_and_honors_stop() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_chess-engine"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();

    thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            match line {
                Ok(line) => {
                    if sender.send(line).is_err() {
                        return;
                    }
                }
                _ => return,
            }
        }
    });

    writeln!(input, "uci").unwrap();
    input.flush().unwrap();
    let handshake = receive_until(&receiver, |line| line == "uciok");
    assert!(handshake.iter().any(|line| line.starts_with("id name ")));
    assert!(handshake
        .iter()
        .any(|line| line.starts_with("option name Threads type spin ")));
    assert!(handshake
        .iter()
        .any(|line| line.starts_with("option name SyzygyPath type string ")));

    writeln!(input, "isready").unwrap();
    input.flush().unwrap();
    assert!(receive_until(&receiver, |line| line == "readyok")
        .iter()
        .any(|line| line == "readyok"));

    writeln!(input, "setoption name Threads value 2").unwrap();
    writeln!(input, "position startpos moves e2e4 e7e5").unwrap();
    writeln!(input, "go depth 3").unwrap();
    input.flush().unwrap();
    let search = receive_until(&receiver, |line| line.starts_with("bestmove "));
    assert!(search.iter().any(|line| line.starts_with("info depth 3 ")));
    assert!(search
        .last()
        .is_some_and(|line| line.starts_with("bestmove ")));

    writeln!(input, "go infinite").unwrap();
    input.flush().unwrap();
    receive_until(&receiver, |line| line.starts_with("info depth 1 "));
    writeln!(input, "stop").unwrap();
    input.flush().unwrap();
    assert!(
        receive_until(&receiver, |line| line.starts_with("bestmove "))
            .last()
            .is_some_and(|line| line.starts_with("bestmove "))
    );

    writeln!(input, "quit").unwrap();
    input.flush().unwrap();
    drop(input);

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            panic!("UCI process did not exit after quit");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn finite_search_finishes_after_stdin_closes() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_chess-engine"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "position startpos").unwrap();
    writeln!(input, "go depth 2").unwrap();
    drop(input);

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success());
    assert!(stdout.contains("info depth 2 "));
    assert!(stdout.lines().any(|line| line.starts_with("bestmove ")));
}

fn receive_until(
    receiver: &mpsc::Receiver<String>,
    predicate: impl Fn(&str) -> bool,
) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut lines = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let line = receiver
            .recv_timeout(remaining)
            .expect("timed out waiting for UCI output");
        let matches = predicate(&line);
        lines.push(line);
        if matches {
            return lines;
        }
    }
}
