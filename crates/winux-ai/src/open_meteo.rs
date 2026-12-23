//! The weather service Open-Meteo: free for non-commercial use, without an account. Its data is under
//! CC BY 4.0 and has to be attributed where it is shown.

use std::time::{Duration, Instant};

use chrono::NaiveDate;
use serde::{Deserialize, de::DeserializeOwned};
use winux_assistant::{
    Language,
    weather::{Day, FORECAST_DAYS, Forecast, Problem, Sky},
};

/// For both questions together.
const TIME_LIMIT: Duration = Duration::from_secs(10);
/// Real answers have a few KiB.
const LARGEST_ANSWER: u64 = 256 * 1024;

pub struct OpenMeteo {
    places: String,
    forecasts: String,
    /// Tests use a server without encryption.
    https_only: bool,
    time_limit: Duration,
}

impl Default for OpenMeteo {
    fn default() -> Self {
        match std::env::var("WINUX_WEATHER_URL") {
            Ok(url) => Self::at(&url),
            Err(_) => Self {
                places: "https://geocoding-api.open-meteo.com".into(),
                forecasts: "https://api.open-meteo.com".into(),
                https_only: true,
                time_limit: TIME_LIMIT,
            },
        }
    }
}

#[derive(Deserialize)]
struct Places {
    #[serde(default)]
    results: Vec<Place>,
}

#[derive(Deserialize)]
struct Place {
    name: String,
    latitude: f64,
    longitude: f64,
    country: Option<String>,
    country_code: Option<String>,
    admin1: Option<String>,
}

#[derive(Deserialize)]
struct Report {
    utc_offset_seconds: i32,
    daily: Daily,
}

#[derive(Deserialize)]
struct Daily {
    time: Vec<NaiveDate>,
    weather_code: Vec<Option<u8>>,
    temperature_2m_max: Vec<Option<f32>>,
    temperature_2m_min: Vec<Option<f32>>,
    precipitation_probability_max: Vec<Option<u8>>,
}

impl OpenMeteo {
    /// A stand-in for both servers.
    fn at(url: &str) -> Self {
        Self {
            places: url.into(),
            forecasts: url.into(),
            https_only: false,
            time_limit: TIME_LIMIT,
        }
    }

    /// The forecast, and how many seconds the clocks at the place are ahead of UTC.
    pub fn forecast(&self, city: &str, language: Language) -> Result<(Forecast, i32), Problem> {
        let end = Instant::now() + self.time_limit;
        // "Lisbon, Portugal": the service only searches for names.
        let (name, region) = city.split_once(',').unwrap_or((city, ""));
        let language = match language {
            Language::English => "en",
            Language::Portuguese => "pt",
        };
        let url = format!("{}/v1/search", self.places);
        let query = [("name", name.trim()), ("count", "10"), ("language", language)];
        let places: Places = self.get(&url, &query, end)?;
        let place = places
            .results
            .into_iter()
            .find(|place| place.is_in(region.trim()))
            .ok_or(Problem::Place)?;

        let url = format!("{}/v1/forecast", self.forecasts);
        // Two decimals are about a kilometer.
        let latitude = format!("{:.2}", place.latitude);
        let longitude = format!("{:.2}", place.longitude);
        let report: Report = self.get(
            &url,
            &[
                ("latitude", &latitude),
                ("longitude", &longitude),
                (
                    "daily",
                    "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max",
                ),
                ("timezone", "auto"),
                ("forecast_days", &FORECAST_DAYS.to_string()),
            ],
            end,
        )?;
        let forecast = Forecast { place: place.title(), days: report.daily.days()? };
        Ok((forecast, report.utc_offset_seconds))
    }

    fn get<T: DeserializeOwned>(
        &self,
        url: &str,
        query: &[(&str, &str)],
        end: Instant,
    ) -> Result<T, Problem> {
        let left = end.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
        let answer = ureq::get(url)
            .query_pairs(query.iter().copied())
            .config()
            .https_only(self.https_only)
            .timeout_global(Some(left))
            .max_redirects(0)
            .user_agent("winux-ai")
            .build()
            .call();
        let text = answer
            .and_then(|mut answer| {
                answer.body_mut().with_config().limit(LARGEST_ANSWER).read_to_string()
            })
            .map_err(|err| {
                // The error could name the address with the city in it, so only tell its kind.
                let problem = match err {
                    ureq::Error::StatusCode(_)
                    | ureq::Error::BodyExceedsLimit(_)
                    | ureq::Error::Protocol(_) => Problem::Service,
                    _ => Problem::Offline,
                };
                tracing::debug!("{err}");
                problem
            })?;
        serde_json::from_str(&text).map_err(|err| {
            tracing::warn!("the answer of the weather service has changed: {err}");
            Problem::Service
        })
    }
}

impl Place {
    fn is_in(&self, region: &str) -> bool {
        let names = [&self.country, &self.country_code, &self.admin1];
        region.is_empty()
            || names.into_iter().flatten().any(|name| name.to_lowercase() == region.to_lowercase())
    }

    fn title(self) -> String {
        let region = self.admin1.filter(|region| *region != self.name);
        let parts: Vec<String> =
            [Some(self.name), region, self.country].into_iter().flatten().collect();
        parts.join(", ")
    }
}

impl Daily {
    fn days(self) -> Result<Vec<Day>, Problem> {
        let count = self.time.len();
        let complete = self.weather_code.len() == count
            && self.temperature_2m_max.len() == count
            && self.temperature_2m_min.len() == count
            && self.precipitation_probability_max.len() == count;
        if count == 0 || !complete {
            tracing::warn!("the weather service sent an incomplete forecast");
            return Err(Problem::Service);
        }
        let days = self.time.into_iter().enumerate().map(|(index, date)| Day {
            date,
            sky: self.weather_code[index].map_or(Sky::Unknown, Sky::from_code),
            highest: self.temperature_2m_max[index],
            lowest: self.temperature_2m_min[index],
            rain: self.precipitation_probability_max[index],
        });
        Ok(days.collect())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread::{self, JoinHandle},
    };

    use super::*;

    const LISBON: &str = r#"{"results":[
        {"name":"Lisboa","latitude":38.72509,"longitude":-9.1498,"country":"Portugal","country_code":"PT","admin1":"Lisboa"},
        {"name":"Lisboa","latitude":-20.1,"longitude":33.7,"country":"Moçambique","country_code":"MZ"}]}"#;
    const REPORT: &str = r#"{"utc_offset_seconds":3600,"daily":{"time":["2026-12-23","2026-12-24"],
        "weather_code":[61,null],"temperature_2m_max":[16.4,15],"temperature_2m_min":[10.5,null],
        "precipitation_probability_max":[80,null]}}"#;

    /// Gives these answers one after the other, and returns what was asked for.
    fn server(answers: &[(&str, &str)]) -> (OpenMeteo, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let service = OpenMeteo::at(&format!("http://{}", listener.local_addr().unwrap()));
        let answers: Vec<String> = answers
            .iter()
            .map(|(status, body)| {
                let length = body.len();
                format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
                )
            })
            .collect();
        let asked = thread::spawn(move || {
            let answer = |answer: String| {
                let (mut stream, _) = listener.accept().unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request: Vec<String> =
                    lines.map(Result::unwrap).take_while(|line| !line.is_empty()).collect();
                stream.write_all(answer.as_bytes()).unwrap();
                request[0].clone()
            };
            answers.into_iter().map(answer).collect()
        });
        (service, asked)
    }

    #[test]
    fn finds_the_place_and_its_forecast() {
        let (service, asked) = server(&[("200 OK", LISBON), ("200 OK", REPORT)]);
        let (forecast, offset) = service.forecast("São Tomé & Co", Language::Portuguese).unwrap();
        assert_eq!((forecast.place.as_str(), offset), ("Lisboa, Portugal", 3600));
        assert_eq!(forecast.days.len(), 2);
        let first = &forecast.days[0];
        assert_eq!((first.sky, first.highest, first.rain), (Sky::Rain, Some(16.4), Some(80)));
        assert_eq!((forecast.days[1].sky, forecast.days[1].lowest), (Sky::Unknown, None));
        let asked = asked.join().unwrap();
        assert!(asked[0].contains("name=S%C3%A3o%20Tom%C3%A9%20%26%20Co&"), "{}", asked[0]);
        assert!(asked[0].contains("language=pt"), "{}", asked[0]);
        assert!(asked[1].contains("latitude=38.73&longitude=-9.15&"), "{}", asked[1]);
    }

    #[test]
    fn the_region_chooses_among_equal_names() {
        let (service, asked) = server(&[("200 OK", LISBON), ("200 OK", REPORT)]);
        let (forecast, _) = service.forecast("lisboa, moçambique", Language::English).unwrap();
        assert_eq!(forecast.place, "Lisboa, Moçambique");
        assert!(asked.join().unwrap()[0].contains("name=lisboa&"));
        let (service, _) = server(&[("200 OK", LISBON)]);
        assert_eq!(service.forecast("Lisboa, Chile", Language::English), Err(Problem::Place));
    }

    #[test]
    fn problems_are_told_apart() {
        let problem = |answers: &[(&str, &str)]| {
            server(answers).0.forecast("Lisboa", Language::English).unwrap_err()
        };
        assert_eq!(problem(&[("200 OK", r#"{"generationtime_ms":0.5}"#)]), Problem::Place);
        assert_eq!(problem(&[("429 Too Many Requests", "{}")]), Problem::Service);
        assert_eq!(problem(&[("200 OK", "<html>")]), Problem::Service);
        assert_eq!(problem(&[("200 OK", LISBON), ("200 OK", "{}")]), Problem::Service);
        let short = REPORT.replace("[61,null]", "[61]");
        assert_eq!(problem(&[("200 OK", LISBON), ("200 OK", &short)]), Problem::Service);
        let long = "x".repeat(LARGEST_ANSWER as usize + 1);
        assert_eq!(problem(&[("200 OK", &long)]), Problem::Service);
        let nobody = OpenMeteo::at("http://127.0.0.1:1");
        assert_eq!(nobody.forecast("Lisboa", Language::English), Err(Problem::Offline));
    }

    #[test]
    fn a_silent_server_is_given_up() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut service = OpenMeteo::at(&format!("http://{}", listener.local_addr().unwrap()));
        service.time_limit = Duration::from_millis(200);
        let start = Instant::now();
        assert_eq!(service.forecast("Lisboa", Language::English), Err(Problem::Offline));
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
