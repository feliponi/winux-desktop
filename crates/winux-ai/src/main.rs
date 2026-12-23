//! Carries out what the user asked for and prints the result, then ends. The interface starts it for each
//! request, so nothing runs and no connection is open unless someone asked.

mod cache;
mod open_meteo;

use std::process::ExitCode;

use winux_assistant::{Language, weather::Answer};

use crate::{cache::Cache, open_meteo::OpenMeteo};

const USAGE: &str = "usage: winux-ai weather <en|pt> <city>";

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,winux_ai=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (language, city) = match args[..] {
        ["weather", "en", city] => (Language::English, city),
        ["weather", "pt", city] => (Language::Portuguese, city),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let answer = weather(city.trim(), language);
    println!("{}", serde_json::to_string(&answer).expect("has only names and numbers"));
    ExitCode::SUCCESS
}

fn weather(city: &str, language: Language) -> Answer {
    let cache = Cache::open();
    let now = std::time::SystemTime::now().into();
    if let Some(forecast) = cache.get(city, language, now) {
        tracing::info!("weather from the cache");
        return Ok(forecast);
    }
    let start = std::time::Instant::now();
    let result = OpenMeteo::default().forecast(city, language);
    // Not the city: where the user lives is private.
    match &result {
        Ok(_) => tracing::info!("weather fetched ms={}", start.elapsed().as_millis()),
        Err(problem) => {
            tracing::info!("no weather: {problem:?} ms={}", start.elapsed().as_millis());
        }
    }
    let (forecast, utc_offset) = result?;
    cache.put(city, language, now, utc_offset, &forecast);
    Ok(forecast)
}
