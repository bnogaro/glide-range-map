//! Draws one map for each request, to measure it and to compare it with other versions.
//!
//! Usage: `glide-range-map-worker LIBRARY OUTPUT_FOLDER`. Reads one JSON request per line, answers one JSON line.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use glide_range_map::form::Form;
use glide_range_map::library::Library;
use glide_range_map::messages::Error;
use glide_range_map::preview::draw;
use serde_json::{Map, Value, json};

fn answer(line: &str, library: &Library, folder: &std::path::Path, number: usize) -> Result<Value, Error> {
    let not_a_request = || Error::plain("this is not a request");
    let request: Value = serde_json::from_str(line).map_err(|_| not_a_request())?;
    let form = Form::load(request.get("form").ok_or_else(not_a_request)?)?;
    let created = match request.get("created").and_then(Value::as_str) {
        Some(date) if !date.is_empty() => date.parse().map_err(|_| not_a_request())?,
        _ => jiff::ZonedDateTime::now().date(),
    };
    let outcome = draw(&form, library, created)?;
    let mut stages = outcome.stages;
    let start = std::time::Instant::now();
    let (mut pdf, mut picture, mut in_frame) = (None, None, 0);
    if let Some(drawing) = &outcome.drawing {
        let paths = (folder.join(format!("map-{number}.pdf")), folder.join(format!("map-{number}.jpg")));
        std::fs::write(&paths.0, &*drawing.pdf).map_err(Error::on(&paths.0))?;
        drawing.picture.write_jpeg(&paths.1)?;
        (pdf, picture, in_frame) = (Some(paths.0), Some(paths.1), drawing.in_frame.len());
    }
    stages.push(("write_files", start.elapsed().as_secs_f64()));
    Ok(json!({
        "pdf": pdf,
        "picture": picture,
        "sites_in_frame": in_frame,
        "warnings": outcome.warnings.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "stages_s": stages.iter().map(|(name, spent)| ((*name).to_owned(), json!(spent))).collect::<Map<_, _>>(),
    }))
}

fn main() -> ExitCode {
    let folders: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [library, folder] = &folders[..] else {
        eprintln!("Usage: glide-range-map-worker LIBRARY OUTPUT_FOLDER");
        return ExitCode::from(2);
    };
    let library = Library::new(library.clone());
    let mut out = std::io::stdout().lock();
    let mut say = |value: &Value| writeln!(out, "{value}").and_then(|()| out.flush());
    if say(&json!({"ready": true})).is_err() {
        return ExitCode::FAILURE;
    }
    for (number, line) in std::io::stdin().lock().lines().enumerate() {
        let Ok(line) = line else { return ExitCode::FAILURE };
        match answer(&line, &library, folder, number) {
            Ok(value) if say(&value).is_ok() => {}
            Ok(_) => return ExitCode::FAILURE,
            Err(error) => {
                eprintln!("Error: {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
