//! The program that the benchmark and the comparisons drive.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn ask(requests: &str) -> (bool, Vec<Value>, String) {
    let folder = tempfile::tempdir().unwrap();
    let mut worker = Command::new(env!("CARGO_BIN_EXE_glide-range-map-worker"))
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/library"))
        .arg(folder.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    worker.stdin.take().unwrap().write_all(requests.as_bytes()).unwrap();
    let output = worker.wait_with_output().unwrap();
    let answers = String::from_utf8(output.stdout).unwrap();
    let answers = answers.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    (output.status.success(), answers, String::from_utf8(output.stderr).unwrap())
}

#[test]
fn answers_each_request() {
    let form = json!({"chart": "blank.pdf", "site_files": ["made-up.cup"], "centre_point": [1.99, 43.41]});
    let request = json!({"form": form, "created": "2026-12-29"});
    let (ended_well, answers, _) = ask(&format!("{request}\n{}\n", json!({"form": form})));
    assert!(ended_well);
    assert_eq!((answers.len(), &answers[0]), (3, &json!({"ready": true})));
    assert_eq!(answers[1]["sites_in_frame"], answers[2]["sites_in_frame"]);
    assert!(answers[1]["pdf"].as_str().unwrap().contains("map"));
}

#[test]
fn stops_at_a_request_that_it_cannot_draw() {
    for request in ["hello", "{}", r#"{"form": {}, "created": "today"}"#] {
        let (ended_well, answers, said) = ask(&format!("{request}\n"));
        assert!(!ended_well && answers.len() == 1);
        assert_eq!(said, "Error: this is not a request\n");
    }
}
