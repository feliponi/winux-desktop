//! Weather forecasts, as `winux-ai` hands them to the interface.

use chrono::{Datelike, Days, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

/// Reaches to the end of the next week from any day.
pub const FORECAST_DAYS: u32 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Today,
    Tomorrow,
    Weekend,
    /// Seven days, beginning today.
    Week,
    /// From the next Monday to the Sunday after it.
    NextWeek,
    /// The next one, which may be today.
    Day(Weekday),
}

impl When {
    /// The first and the last day.
    pub fn days(self, today: NaiveDate) -> (NaiveDate, NaiveDate) {
        let next = |weekday: Weekday| {
            let days = weekday.days_since(today.weekday());
            today + Days::new(days.into())
        };
        match self {
            Self::Today => (today, today),
            Self::Tomorrow => (today + Days::new(1), today + Days::new(1)),
            // On Sunday, what is left of it.
            Self::Weekend if today.weekday() == Weekday::Sun => (today, today),
            Self::Weekend => (next(Weekday::Sat), next(Weekday::Sun)),
            Self::Week => (today, today + Days::new(6)),
            Self::NextWeek => {
                let sunday = next(Weekday::Sun);
                (sunday + Days::new(1), sunday + Days::new(7))
            }
            Self::Day(weekday) => (next(weekday), next(weekday)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Forecast {
    /// The place that was found, with its region and country: names are not unique.
    pub place: String,
    /// The first one is the current day at that place.
    pub days: Vec<Day>,
}

impl Forecast {
    pub fn on(&self, when: When) -> &[Day] {
        let Some(today) = self.days.first() else { return &[] };
        let (first, last) = when.days(today.date);
        let start = self.days.partition_point(|day| day.date < first);
        let end = self.days.partition_point(|day| day.date <= last);
        &self.days[start..end]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub date: NaiveDate,
    pub sky: Sky,
    /// In degrees Celsius.
    pub highest: Option<f32>,
    pub lowest: Option<f32>,
    /// How likely rain or snow is, in percent.
    pub rain: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sky {
    Clear,
    /// Sun and clouds.
    Partly,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
    Unknown,
}

impl Sky {
    /// From the numbers of the World Meteorological Organization.
    pub fn from_code(code: u8) -> Self {
        match code {
            0 => Self::Clear,
            1 | 2 => Self::Partly,
            3 => Self::Cloudy,
            45 | 48 => Self::Fog,
            51..=67 | 80..=82 => Self::Rain,
            71..=77 | 85 | 86 => Self::Snow,
            95..=99 => Self::Storm,
            _ => Self::Unknown,
        }
    }
}

/// Why there is no forecast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Problem {
    /// The service could not be reached, or not in time.
    Offline,
    /// There is no place of this name.
    Place,
    /// The service answered something that we do not understand.
    Service,
}

/// What `winux-ai` prints.
pub type Answer = Result<Forecast, Problem>;

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    #[test]
    fn days_follow_the_calendar() {
        // The 23rd is a Wednesday.
        let days = |when: When, today| {
            let (first, last) = when.days(date(today));
            (first.day(), last.day())
        };
        assert_eq!(days(When::Today, 23), (23, 23));
        assert_eq!(days(When::Tomorrow, 23), (24, 24));
        assert_eq!(days(When::Weekend, 23), (26, 27));
        assert_eq!(days(When::Weekend, 26), (26, 27), "on Saturday");
        assert_eq!(days(When::Weekend, 27), (27, 27), "on Sunday");
        assert_eq!(days(When::Week, 23), (23, 29));
        assert_eq!(days(When::NextWeek, 14), (21, 27), "on Monday");
        assert_eq!(days(When::NextWeek, 20), (21, 27), "on Sunday");
        assert_eq!(days(When::Day(Weekday::Wed), 23), (23, 23));
        assert_eq!(days(When::Day(Weekday::Tue), 23), (29, 29));
    }

    #[test]
    fn a_forecast_shows_only_the_days_it_has() {
        let day = |number| Day {
            date: date(number),
            sky: Sky::Clear,
            highest: None,
            lowest: None,
            rain: None,
        };
        let forecast = Forecast { place: String::new(), days: (23..27).map(day).collect() };
        let shown = |when| forecast.on(when).iter().map(|day| day.date.day()).collect::<Vec<_>>();
        assert_eq!(shown(When::Weekend), [26]);
        assert_eq!(shown(When::Week), [23, 24, 25, 26]);
        assert_eq!(shown(When::NextWeek), [0; 0]);
        assert!(Forecast { place: String::new(), days: vec![] }.on(When::Today).is_empty());
    }

    #[test]
    fn answers_survive_the_way_to_the_interface() {
        let day = Day {
            date: date(23),
            sky: Sky::Storm,
            highest: Some(16.4),
            lowest: Some(-0.5),
            rain: None,
        };
        let forecast = Forecast { place: "Lisboa".into(), days: vec![day] };
        for answer in [Ok(forecast), Err(Problem::Place)] {
            let text = serde_json::to_string(&answer).unwrap();
            assert_eq!(serde_json::from_str::<Answer>(&text).unwrap(), answer, "{text}");
        }
    }
}
