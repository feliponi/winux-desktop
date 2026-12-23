//! Keeps forecasts for an hour, so that asking again needs no connection.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use winux_assistant::{Language, weather::Forecast};

const LIFETIME: TimeDelta = TimeDelta::hours(1);
const MOST_CITIES: usize = 8;

pub struct Cache {
    /// Absent without a home directory; then nothing is kept.
    path: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    city: String,
    portuguese: bool,
    fetched: DateTime<Utc>,
    utc_offset: i32,
    forecast: Forecast,
}

impl Cache {
    pub fn open() -> Self {
        let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
        let folder = var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(Path::new(&var("HOME")?).join(".cache")));
        Self { path: folder.map(|folder| folder.join("winux/weather.json")) }
    }

    pub fn get(&self, city: &str, language: Language, now: DateTime<Utc>) -> Option<Forecast> {
        let entry = self.load().into_iter().find(|entry| entry.is_for(city, language))?;
        // Its first day has to be today at that place.
        let there = now + TimeDelta::seconds(entry.utc_offset.into());
        let current = entry.is_fresh(now)
            && entry.forecast.days.first().is_some_and(|day| day.date == there.date_naive());
        current.then_some(entry.forecast)
    }

    pub fn put(
        &self,
        city: &str,
        language: Language,
        now: DateTime<Utc>,
        utc_offset: i32,
        forecast: &Forecast,
    ) {
        let mut entries = self.load();
        entries.retain(|entry| !entry.is_for(city, language) && entry.is_fresh(now));
        entries.truncate(MOST_CITIES - 1);
        let entry = Entry {
            city: city.to_lowercase(),
            portuguese: language == Language::Portuguese,
            fetched: now,
            utc_offset,
            forecast: forecast.clone(),
        };
        entries.insert(0, entry);
        if let Err(err) = self.save(&entries) {
            tracing::warn!("could not keep the forecast: {err}");
        }
    }

    fn load(&self) -> Vec<Entry> {
        let text = self.path.as_ref().and_then(|path| fs::read_to_string(path).ok());
        // Whatever is wrong with it, it will be replaced.
        text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    fn save(&self, entries: &[Entry]) -> io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        fs::create_dir_all(path.parent().unwrap_or(Path::new("/")))?;
        // In one step: another request may be reading it. Only for the user: it tells where they live.
        let new = path.with_extension(format!("json.{}", std::process::id()));
        let _ = fs::remove_file(&new);
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?;
        file.write_all(serde_json::to_string(entries)?.as_bytes())?;
        fs::rename(new, path)
    }
}

impl Entry {
    fn is_for(&self, city: &str, language: Language) -> bool {
        self.city == city.to_lowercase() && self.portuguese == (language == Language::Portuguese)
    }

    fn is_fresh(&self, now: DateTime<Utc>) -> bool {
        // The clock may have been set back.
        (TimeDelta::zero()..LIFETIME).contains(&(now - self.fetched))
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use winux_assistant::weather::{Day, Sky};

    use super::*;

    fn at(time: &str) -> DateTime<Utc> {
        time.parse().unwrap()
    }

    fn forecast(date: &str) -> Forecast {
        let date = date.parse().unwrap();
        let day = Day { date, sky: Sky::Clear, highest: None, lowest: None, rain: None };
        Forecast { place: "Lisboa".into(), days: vec![day] }
    }

    /// A folder that is removed again at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> (Self, Cache) {
            let folder =
                std::env::temp_dir().join(format!("winux-ai-{name}-{}", std::process::id()));
            let path = folder.join("winux/weather.json");
            (Self(folder), Cache { path: Some(path) })
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_forecast_is_kept_for_an_hour() {
        let (_folder, cache) = Folder::new("hour");
        let (start, forecast) = (at("2026-12-23T12:00:00Z"), forecast("2026-12-23"));
        let get = |city, language, time| cache.get(city, language, at(time)).is_some();
        assert!(!get("Lisboa", Language::English, "2026-12-23T12:00:00Z"));
        cache.put("Lisboa", Language::English, start, 0, &forecast);
        assert!(get("lisboa", Language::English, "2026-12-23T12:59:59Z"));
        assert!(!get("Lisboa", Language::English, "2026-12-23T13:00:00Z"));
        assert!(!get("Lisboa", Language::English, "2026-12-23T11:59:59Z"));
        assert!(!get("Lisboa", Language::Portuguese, "2026-12-23T12:00:00Z"));
        assert!(!get("Porto", Language::English, "2026-12-23T12:00:00Z"));
        let mode = fs::metadata(cache.path.as_ref().unwrap()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_new_day_needs_a_new_forecast() {
        let (_folder, cache) = Folder::new("day");
        // Half past eleven in the evening, one hour ahead of UTC.
        cache.put(
            "Berlin",
            Language::English,
            at("2026-12-23T22:30:00Z"),
            3600,
            &forecast("2026-12-23"),
        );
        let get = |time| cache.get("Berlin", Language::English, at(time)).is_some();
        assert!(get("2026-12-23T22:59:00Z"));
        assert!(!get("2026-12-23T23:01:00Z"));
    }

    #[test]
    fn damaged_files_are_replaced_and_old_cities_dropped() {
        let (_folder, cache) = Folder::new("damaged");
        let path = cache.path.clone().unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[{").unwrap();
        let (now, forecast) = (at("2026-12-23T12:00:00Z"), forecast("2026-12-23"));
        for number in 0..20 {
            cache.put(&format!("City {number}"), Language::English, now, 0, &forecast);
        }
        assert_eq!(cache.load().len(), MOST_CITIES);
        assert!(cache.get("City 19", Language::English, now).is_some());
        let nowhere = Cache { path: None };
        nowhere.put("Lisboa", Language::English, now, 0, &forecast);
        assert!(nowhere.get("Lisboa", Language::English, now).is_none());
    }
}
