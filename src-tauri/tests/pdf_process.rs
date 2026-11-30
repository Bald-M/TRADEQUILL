//! Real app entry + pipe supervisor tests. A custom harness lets this test executable
//! act as a native fault worker on both platforms, without production test flags.
#[path = "support/pdf.rs"]
mod pdf;
#[path = "../src/catalog/pdf_process.rs"]
mod pdf_process;

use std::{
    io::{Read, Write},
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn app() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tradequill"));
    command.arg("--tradequill-extract-pdf");
    command
}

fn fixture(mode: &str, marker: &std::path::Path) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.arg("--fixture").arg(mode).arg(marker);
    command
}

fn fault_worker(mode: &str, marker: &str) {
    std::fs::write(marker, b"started").unwrap();
    match mode {
        "exit" => std::process::exit(19),
        "blocked-input" => {
            for tick in 0u64..=u64::MAX {
                std::fs::write(marker, tick.to_le_bytes()).unwrap();
                thread::sleep(Duration::from_millis(20));
            }
        }
        "hung-output" => {
            std::io::copy(&mut std::io::stdin(), &mut std::io::sink()).unwrap();
            for tick in 0u64..=u64::MAX {
                std::fs::write(marker, tick.to_le_bytes()).unwrap();
                thread::sleep(Duration::from_millis(20));
            }
        }
        "invalid" => {
            let mut input = Vec::new();
            std::io::stdin().read_to_end(&mut input).unwrap();
            assert_eq!(input, b"protocol input");
            print!("not a JSON response");
        }
        "oversized" => {
            let _ = std::io::stdout().write_all(&vec![b'x'; 4_000_001]);
        }
        "empty-pages" => print!(r#"{{"pages":[],"error":null}}"#),
        _ => panic!("unknown fixture"),
    }
}

fn fault(mode: &str, bytes: Vec<u8>, timeout: Duration, message: &str) {
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("heartbeat");
    let start = Instant::now();
    let error = pdf_process::parse(fixture(mode, &marker), bytes, timeout).unwrap_err();
    assert!(error.contains(message), "{mode}: {error}");
    assert!(
        start.elapsed() < timeout + Duration::from_secs(5),
        "{mode}: cleanup blocked"
    );
    if mode == "blocked-input" || mode == "hung-output" {
        assert!(start.elapsed() >= timeout, "timeout fired early");
        let heartbeat = std::fs::read(&marker).expect("fault worker started");
        thread::sleep(Duration::from_millis(100));
        assert_eq!(
            std::fs::read(&marker).unwrap(),
            heartbeat,
            "worker survived timeout"
        );
    }
    println!("PASS {mode}: {error}");
    // A fresh real-worker import after every failure proves future work can run.
    successful_import();
}

fn successful_import() {
    let pages = pdf_process::parse(
        app(),
        pdf::synthetic_pdf(&[Some("Synthetic steel"), None, Some("MOQ 100 pieces")]),
        pdf_process::PDF_TIMEOUT,
    )
    .unwrap();
    assert_eq!(pages.len(), 3);
    assert_eq!(pages[0].page, 1);
    assert_eq!(pages[0].text, "Synthetic steel");
    assert_eq!(pages[1].page, 2);
    assert!(pages[1].text.is_empty());
    assert_eq!(pages[2].page, 3);
    assert_eq!(pages[2].text, "MOQ 100 pieces");
}

fn rejected_inputs() {
    for (bytes, expected) in [
        (pdf::synthetic_pdf(&[None]), "OCR"),
        (b"%PDF-corrupt".to_vec(), "损坏"),
        (vec![b'x'; 5 * 1024 * 1024 + 1], "5 MiB"),
    ] {
        let error = pdf_process::parse(app(), bytes, pdf_process::PDF_TIMEOUT).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    successful_import();
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--fixture") {
        fault_worker(&args[2], &args[3]);
        return;
    }
    // Fail a regression that hangs in wait/join instead of hanging CI forever.
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(45));
        eprintln!("PDF process regression exceeded the test watchdog");
        std::process::abort();
    });
    successful_import();
    rejected_inputs();
    fault(
        "exit",
        vec![b'x'; 5 * 1024 * 1024],
        pdf_process::PDF_TIMEOUT,
        "退出",
    );
    fault(
        "invalid",
        b"protocol input".to_vec(),
        pdf_process::PDF_TIMEOUT,
        "无效",
    );
    fault("oversized", vec![], pdf_process::PDF_TIMEOUT, "过大");
    fault(
        "blocked-input",
        vec![b'x'; 5 * 1024 * 1024],
        pdf_process::PDF_TIMEOUT,
        "10 秒",
    );
    fault(
        "hung-output",
        vec![b'x'; 5 * 1024 * 1024],
        Duration::from_secs(2),
        "10 秒",
    );
    fault("empty-pages", vec![], pdf_process::PDF_TIMEOUT, "无效");
    println!("PDF production entry, page locations, rejected inputs, faults, timeout cleanup and retries passed");
}
