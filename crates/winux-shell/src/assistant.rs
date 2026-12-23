//! Answers to requests in the Start menu. `winux-ai` finds them out; it runs only while someone waits.

use std::{path::PathBuf, process::Stdio, time::Duration};

use chrono::{Datelike, Weekday};
use iced::{
    Alignment, Element, Length, Padding, Task,
    task::Handle as TaskHandle,
    widget::{button, column, container, image, row, space, text, text_input},
};
use winux_assistant::{
    Intent, Language,
    weather::{Answer, Day, Forecast, Problem, Sky, When},
};
use winux_ui::{style, symbol};

use crate::app::Message;

/// The name of the field for the city.
pub const CITY: &str = "start-city";

/// `winux-ai` gives up by itself before that.
const TIME_LIMIT: Duration = Duration::from_secs(15);
const LINE: f32 = 40.0;
const PADDING: f32 = 12.0;

/// A request that was recognized in the search field.
pub struct Request {
    when: When,
    city: Option<String>,
    language: Language,
    state: State,
    /// Ends the search when it is dropped.
    _task: Option<TaskHandle>,
}

enum State {
    /// Nothing happens before the user wants it.
    Offered,
    /// There is no city in the request or the settings.
    Asking {
        typed: String,
        problem: Option<Problem>,
    },
    Searching,
    Found(Forecast),
    Failed(Problem),
}

/// What `submit` leads to.
pub enum Next {
    Nothing,
    AskCity,
    Search(Task<Message>),
}

impl Request {
    pub fn understand(query: &str) -> Option<Self> {
        let Intent::Weather { when, city, language } = winux_assistant::understand(query)?;
        Some(Self { when, city, language, state: State::Offered, _task: None })
    }

    pub fn is_asking(&self) -> bool {
        matches!(self.state, State::Asking { .. })
    }

    pub fn type_city(&mut self, text: String) {
        if let State::Asking { typed, .. } = &mut self.state {
            *typed = text;
        }
    }

    /// The user pressed Enter. `usual` is the city in the settings.
    pub fn submit(&mut self, usual: Option<&str>) -> Next {
        let city = match &self.state {
            State::Offered | State::Failed(_) => self.city.as_deref().or(usual),
            State::Asking { typed, .. } => Some(typed.as_str()),
            State::Searching | State::Found(_) => return Next::Nothing,
        };
        let city = city.map(str::trim).filter(|city| !city.is_empty());
        let Some(city) = city.map(ToString::to_string) else {
            if self.is_asking() {
                return Next::Nothing;
            }
            self.state = State::Asking { typed: String::new(), problem: None };
            return Next::AskCity;
        };
        let asked = self.is_asking().then(|| city.clone());
        let search = Task::perform(search(city, self.language), move |answer| {
            Message::Answer(asked.clone(), answer)
        });
        let (search, handle) = search.abortable();
        self._task = Some(handle.abort_on_drop());
        self.state = State::Searching;
        Next::Search(search)
    }

    /// Takes the answer. `asked` is the city if the user typed it because we wanted to know.
    pub fn answer(&mut self, asked: Option<String>, answer: Answer) {
        self.state = match (answer, asked) {
            (Ok(forecast), _) if forecast.on(self.when).is_empty() => {
                State::Failed(Problem::Service)
            }
            (Ok(forecast), _) => State::Found(forecast),
            (Err(problem), Some(typed)) => State::Asking { typed, problem: Some(problem) },
            (Err(problem), None) => State::Failed(problem),
        };
    }

    /// The space it takes above the list.
    pub fn height(&self) -> f32 {
        let content = match &self.state {
            State::Offered | State::Searching | State::Failed(_) => LINE,
            State::Asking { problem: None, .. } => 60.0,
            State::Asking { .. } => 84.0,
            State::Found(_) => 172.0,
        };
        content + 2.0 * PADDING
    }

    pub fn view<'a>(&'a self, symbols: &'a Skies, selected: bool) -> Element<'a, Message> {
        let say = |english: &'static str, portuguese: &'static str| match self.language {
            Language::English => english,
            Language::Portuguese => portuguese,
        };
        let content: Element<'a, Message> = match &self.state {
            State::Offered => {
                let title = match &self.city {
                    Some(city) => format!("{} {city}", say("Weather in", "Previsão do tempo em")),
                    None => say("Weather forecast", "Previsão do tempo").into(),
                };
                let hint = say("Press Enter", "Pressione Enter");
                let line = row![
                    symbols.picture(Sky::Partly, 24.0),
                    container(text(title).size(13).wrapping(text::Wrapping::None))
                        .width(Length::Fill)
                        .clip(true),
                    text(hint).size(12).color(style::FAINT)
                ];
                button(line.spacing(12).align_y(Alignment::Center).height(LINE))
                    .padding(Padding::ZERO.horizontal(10.0))
                    .width(Length::Fill)
                    .style(style::flat(selected))
                    .on_press(Message::Ask)
                    .into()
            }
            State::Asking { typed, problem } => {
                let field = text_input(say("City", "Cidade"), typed)
                    .id(CITY)
                    .on_input(Message::City)
                    .on_submit(Message::Ask)
                    .padding(8)
                    .style(style::field);
                let question = say(
                    "Which city? It is saved in the settings.",
                    "Qual cidade? Ela fica gravada nas configurações.",
                );
                column![text(question).size(13)]
                    .push(problem.map(|problem| text(self.explain(problem)).size(13)))
                    .push(field)
                    .spacing(8)
                    .into()
            }
            State::Searching => line(say("Looking it up…", "Buscando…").into()),
            State::Failed(problem) => line(self.explain(*problem)),
            State::Found(forecast) => self.view_forecast(forecast, symbols),
        };
        container(content)
            .padding(PADDING)
            .width(Length::Fill)
            .height(self.height())
            .style(style::card)
            .into()
    }

    fn view_forecast<'a>(
        &self,
        forecast: &'a Forecast,
        symbols: &'a Skies,
    ) -> Element<'a, Message> {
        let days = forecast.on(self.when).iter().map(|day| self.view_day(day, symbols));
        let source = match self.language {
            Language::English => "Weather data by Open-Meteo.com (CC BY 4.0)",
            Language::Portuguese => "Dados do tempo: Open-Meteo.com (CC BY 4.0)",
        };
        let place = text(&forecast.place).size(14).wrapping(text::Wrapping::None);
        column![
            container(place).height(20).clip(true),
            row(days).spacing(4).height(Length::Fill),
            text(source).size(11).color(style::FAINT)
        ]
        .spacing(6)
        .into()
    }

    fn view_day<'a>(&self, day: &Day, symbols: &'a Skies) -> Element<'a, Message> {
        let degrees = |value: Option<f32>| {
            // Not "-0".
            value.map_or("–".into(), |value| format!("{}°", value.round() as i32))
        };
        let rain = match (day.rain, self.language) {
            (None, _) => String::new(),
            (Some(rain), Language::English) => format!("Rain {rain}%"),
            (Some(rain), Language::Portuguese) => format!("Chuva {rain}%"),
        };
        let (weekday, sky) =
            (weekday(day.date.weekday(), self.language), name(day.sky, self.language));
        let date = match self.language {
            Language::English => format!("{weekday} {}", day.date.day()),
            Language::Portuguese => format!("{weekday}, {}", day.date.day()),
        };
        let small = |content: String| text(content).size(11).color(style::FAINT);
        column![
            text(date).size(12),
            symbols.picture(day.sky, 40.0),
            small(sky.into()),
            row![text(degrees(day.highest)).size(15), small(degrees(day.lowest))]
                .spacing(5)
                .align_y(Alignment::Center),
            small(rain)
        ]
        .spacing(4)
        .width(Length::FillPortion(1))
        .align_x(Alignment::Center)
        .into()
    }

    fn explain(&self, problem: Problem) -> String {
        let english = self.language == Language::English;
        match problem {
            Problem::Offline if english => {
                "The weather service cannot be reached. Is there a connection?"
            }
            Problem::Offline => "Não foi possível falar com o serviço. Há conexão com a internet?",
            Problem::Place if english => "There is no city of this name.",
            Problem::Place => "Cidade não encontrada.",
            Problem::Service if english => {
                "The weather service has no usable answer. Try again later."
            }
            Problem::Service => "O serviço não deu uma resposta útil. Tente mais tarde.",
        }
        .into()
    }
}

fn line<'a>(content: String) -> Element<'a, Message> {
    container(text(content).size(13)).center_y(LINE).into()
}

fn weekday(day: Weekday, language: Language) -> &'static str {
    let index = day.num_days_from_monday() as usize;
    match language {
        Language::English => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][index],
        Language::Portuguese => ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"][index],
    }
}

fn name(sky: Sky, language: Language) -> &'static str {
    let (english, portuguese) = match sky {
        Sky::Clear => ("Sunny", "Sol"),
        Sky::Partly => ("Some clouds", "Sol e nuvens"),
        Sky::Cloudy => ("Cloudy", "Nublado"),
        Sky::Fog => ("Fog", "Neblina"),
        Sky::Rain => ("Rain", "Chuva"),
        Sky::Snow => ("Snow", "Neve"),
        Sky::Storm => ("Storm", "Tempestade"),
        Sky::Unknown => ("", ""),
    };
    if language == Language::English { english } else { portuguese }
}

/// Asks `winux-ai`, which ends when this is dropped.
async fn search(city: String, language: Language) -> Answer {
    let language = if language == Language::English { "en" } else { "pt" };
    let child = tokio::process::Command::new(program())
        .args(["weather", language, &city])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(TIME_LIMIT, child).await {
        Ok(Ok(output)) => serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
            tracing::error!("winux-ai gave no answer ({}): {err}", output.status);
            Err(Problem::Service)
        }),
        Ok(Err(err)) => {
            tracing::error!("could not start winux-ai: {err}");
            Err(Problem::Service)
        }
        Err(_) => Err(Problem::Offline),
    }
}

/// Beside this program, as built and as installed, or else wherever programs are.
fn program() -> PathBuf {
    std::env::current_exe()
        .map(|path| path.with_file_name("winux-ai"))
        .ok()
        .filter(|path| path.is_file())
        .unwrap_or_else(|| "winux-ai".into())
}

/// The pictures for the sky.
pub struct Skies(Vec<(Sky, image::Handle)>);

impl Skies {
    pub fn new() -> Self {
        const SUN: &str = r##"<circle cx="32" cy="32" r="13" fill="#f5a623"/><path d="M32 6v8M32 50v8M6 32h8M50 32h8M13.6 13.6l5.7 5.7M44.7 44.7l5.7 5.7M13.6 50.4l5.7-5.7M44.7 19.3l5.7-5.7" stroke="#f5a623" stroke-width="4" stroke-linecap="round"/>"##;
        const SMALL_SUN: &str = r##"<circle cx="42" cy="22" r="11" fill="#f5a623"/><path d="M42 3v5M61 22h-5M55.4 8.6l-3.5 3.5M28.6 8.6l3.5 3.5" stroke="#f5a623" stroke-width="3.5" stroke-linecap="round"/>"##;
        let cloud = |y: i32, color: &str| {
            format!(
                r#"<g transform="translate(0 {y})" fill="{color}"><circle cx="20" cy="36" r="11"/><circle cx="34" cy="28" r="14"/><circle cx="47" cy="37" r="10"/><rect x="20" y="34" width="27" height="13"/></g>"#
            )
        };
        let gray = "#8a97a8";
        let drops = r##"<path d="M22 46l-4 10M34 46l-4 10M46 46l-4 10" stroke="#2f7fd6" stroke-width="4" stroke-linecap="round"/>"##;
        let flakes = r##"<g fill="#6fa8dc"><circle cx="20" cy="50" r="3"/><circle cx="33" cy="57" r="3"/><circle cx="46" cy="50" r="3"/></g>"##;
        let bolt = r##"<path d="M35 38 25 52h8l-4 11 13-16h-8l5-9z" fill="#f5a623"/>"##;
        let fog = r##"<path d="M12 52h40M18 60h28" stroke="#8a97a8" stroke-width="4" stroke-linecap="round"/>"##;
        let pictures = [
            (Sky::Clear, SUN.to_string()),
            (Sky::Partly, format!("{SMALL_SUN}{}", cloud(8, gray))),
            (Sky::Cloudy, cloud(2, gray)),
            (Sky::Fog, format!("{}{fog}", cloud(-4, gray))),
            (Sky::Rain, format!("{}{drops}", cloud(-8, gray))),
            (Sky::Snow, format!("{}{flakes}", cloud(-8, gray))),
            (Sky::Storm, format!("{}{bolt}", cloud(-8, "#66758a"))),
        ];
        let draw = |(sky, content): (Sky, String)| {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">{content}</svg>"#
            );
            Some((sky, symbol(&svg)?))
        };
        Self(pictures.into_iter().filter_map(draw).collect())
    }

    fn picture(&self, sky: Sky, size: f32) -> Element<'_, Message> {
        match self.0.iter().find(|(known, _)| *known == sky) {
            Some((_, picture)) => image(picture.clone()).width(size).height(size).into(),
            None => space().width(size).height(size).into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str) -> Request {
        Request::understand(text).unwrap()
    }

    fn found() -> Answer {
        let day = |date: &str| Day {
            date: date.parse().unwrap(),
            sky: Sky::Rain,
            highest: Some(-0.4),
            lowest: None,
            rain: Some(80),
        };
        let days = ["2026-12-23", "2026-12-24"].map(day).into();
        Ok(Forecast { place: "Lisboa".into(), days })
    }

    #[test]
    fn every_sky_has_a_picture() {
        assert_eq!(Skies::new().0.len(), 7);
    }

    #[test]
    fn asks_for_a_city_only_without_one() {
        let mut weather = request("weather tomorrow");
        assert!(matches!(weather.submit(None), Next::AskCity));
        assert!(matches!(weather.submit(None), Next::Nothing), "nothing typed yet");
        weather.type_city(" ".into());
        assert!(matches!(weather.submit(None), Next::Nothing));
        weather.type_city("Lisboa".into());
        assert!(matches!(weather.submit(None), Next::Search(_)));
        assert!(matches!(weather.submit(None), Next::Nothing), "already on its way");
        assert!(matches!(request("weather").submit(Some(" ")), Next::AskCity));
        assert!(matches!(request("weather").submit(Some("Porto")), Next::Search(_)));
        assert!(matches!(request("weather in Porto").submit(None), Next::Search(_)));
    }

    #[test]
    fn a_wrong_city_can_be_corrected() {
        let mut weather = request("weather tomorrow");
        weather.answer(Some("Lisbao".into()), Err(Problem::Place));
        assert!(
            matches!(&weather.state, State::Asking { typed, problem: Some(_) } if typed == "Lisbao")
        );
        // The one in the request or the settings is not ours to ask for again.
        weather.answer(None, Err(Problem::Place));
        assert!(matches!(weather.state, State::Failed(Problem::Place)));
        assert!(matches!(weather.submit(Some("Lisboa")), Next::Search(_)), "try again");
        weather.answer(None, found());
        assert!(matches!(weather.state, State::Found(_)));
        assert!(matches!(weather.submit(Some("Lisboa")), Next::Nothing));
    }

    #[test]
    fn a_forecast_without_the_wanted_days_is_no_answer() {
        let mut weather = request("weather next week");
        weather.answer(None, found());
        assert!(matches!(weather.state, State::Failed(Problem::Service)));
    }
}
