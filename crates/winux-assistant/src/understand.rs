//! Recognizes requests in Portuguese and English.
//!
//! Every word has to make sense in a request: a wrong guess is worse than none, because the same field
//! searches for programs.

use chrono::Weekday;

use crate::{Intent, Language, weather::When};

/// Ways to ask, without accents. Longer ones first, where one begins like another.
const TOPICS: &[(&str, Topic, Option<Language>)] = &[
    ("previsao do tempo", Topic::Forecast, Some(Language::Portuguese)),
    ("previsao meteorologica", Topic::Forecast, Some(Language::Portuguese)),
    ("previsao", Topic::Forecast, Some(Language::Portuguese)),
    ("tempo", Topic::Tempo, Some(Language::Portuguese)),
    ("clima", Topic::Forecast, Some(Language::Portuguese)),
    ("temperatura", Topic::Hint, Some(Language::Portuguese)),
    ("chover", Topic::Hint, Some(Language::Portuguese)),
    ("chove", Topic::Hint, Some(Language::Portuguese)),
    ("chuva", Topic::Hint, Some(Language::Portuguese)),
    ("fazer sol", Topic::Hint, Some(Language::Portuguese)),
    ("fazer frio", Topic::Hint, Some(Language::Portuguese)),
    ("fazer calor", Topic::Hint, Some(Language::Portuguese)),
    ("weather forecast", Topic::Forecast, Some(Language::English)),
    ("weather", Topic::Forecast, Some(Language::English)),
    ("forecast", Topic::Forecast, Some(Language::English)),
    ("temperature", Topic::Hint, Some(Language::English)),
    ("rain", Topic::Hint, Some(Language::English)),
    ("snow", Topic::Hint, Some(Language::English)),
    ("sunny", Topic::Hint, Some(Language::English)),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Topic {
    /// Clearly about the weather, even alone or right before the name of a place.
    Forecast,
    /// Also means time, but a short request with nothing else in it is about the weather.
    Tempo,
    /// Needs more words around it.
    Hint,
}

const TIMES: &[(&str, When)] = &[
    ("proxima semana", When::NextWeek),
    ("semana que vem", When::NextWeek),
    ("next week", When::NextWeek),
    ("fim de semana", When::Weekend),
    ("final de semana", When::Weekend),
    ("fds", When::Weekend),
    ("weekend", When::Weekend),
    ("semana", When::Week),
    ("week", When::Week),
    ("proximos dias", When::Week),
    ("next days", When::Week),
    ("next few days", When::Week),
    ("hoje", When::Today),
    ("agora", When::Today),
    ("today", When::Today),
    ("tonight", When::Today),
    ("now", When::Today),
    ("amanha", When::Tomorrow),
    ("tomorrow", When::Tomorrow),
    ("tomorrows", When::Tomorrow),
    ("todays", When::Today),
    ("segunda feira", When::Day(Weekday::Mon)),
    ("terca feira", When::Day(Weekday::Tue)),
    ("quarta feira", When::Day(Weekday::Wed)),
    ("quinta feira", When::Day(Weekday::Thu)),
    ("sexta feira", When::Day(Weekday::Fri)),
    ("segunda", When::Day(Weekday::Mon)),
    ("terca", When::Day(Weekday::Tue)),
    ("quarta", When::Day(Weekday::Wed)),
    ("quinta", When::Day(Weekday::Thu)),
    ("sexta", When::Day(Weekday::Fri)),
    ("sabado", When::Day(Weekday::Sat)),
    ("domingo", When::Day(Weekday::Sun)),
    ("monday", When::Day(Weekday::Mon)),
    ("tuesday", When::Day(Weekday::Tue)),
    ("wednesday", When::Day(Weekday::Wed)),
    ("thursday", When::Day(Weekday::Thu)),
    ("friday", When::Day(Weekday::Fri)),
    ("saturday", When::Day(Weekday::Sat)),
    ("sunday", When::Day(Weekday::Sun)),
];

/// The name of a place may follow these.
const BEFORE_PLACES: &[&str] = &[
    "em", "no", "na", "nos", "nas", "para", "pra", "de", "do", "da", "dos", "das", "in", "for",
    "at", "of",
];

/// Words that say nothing about what is wanted.
const FILLERS: &str = "a o as os e um uma ao me eu qual como esta estara estar vai ser sera fica ficara ter \
    veja ver mostra mostre mostrar diga dizer quero saber consulte busque favor por aqui neste nesta este \
    deste desta proximo a noite tarde manha durante \
    the is it will be going to what whats s how like show me tell check please this next on i want know \
    a an there gonna here morning evening afternoon during do does think can you look up get";

struct Word<'a> {
    written: &'a str,
    plain: String,
}

/// What a text asks for, or nothing if it is not certain.
pub fn understand(text: &str) -> Option<Intent> {
    // Nobody writes this much for a forecast.
    if text.len() > 200 {
        return None;
    }
    let words: Vec<Word> = text
        .split(|char: char| !(char.is_alphanumeric() || matches!(char, '\'' | '’' | ',')))
        .flat_map(|word| word.split_inclusive(','))
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|written| Word { written, plain: plain(written) })
        .collect();

    // The parts between what is known.
    let mut rest = vec![&words[..]];
    let (topic, language) = take(&mut rest, TOPICS, |(text, ..)| text)
        .map(|(_, topic, language)| (*topic, *language))?;
    // "Previsão do tempo" and then "chuva" is the same request.
    while take(&mut rest, TOPICS, |(text, ..)| text).is_some() {}
    let when = take(&mut rest, TIMES, |(text, _)| text).map(|(_, when)| *when);
    if take(&mut rest, TIMES, |(text, _)| text).is_some() {
        return None;
    }

    let mut city = None;
    for (index, part) in rest.iter().enumerate() {
        let known = |word: &Word| {
            BEFORE_PLACES.contains(&word.plain.as_str())
                || FILLERS.split_whitespace().any(|filler| filler == word.plain)
        };
        let Some(start) = part.iter().position(|word| !known(word)) else { continue };
        // "São Paulo para o", before a time.
        let end = part.iter().rposition(|word| !known(word)).map_or(start, |last| last + 1);
        let place = &part[start..end];
        let announced = start > 0 && BEFORE_PLACES.contains(&part[start - 1].plain.as_str());
        // "Do" and "a" are parts of requests, but also of names such as "A Coruña".
        let named = topic != Topic::Hint && start == 0 && index > 0;
        let sensible = place.len() <= 5
            && place.iter().all(|word| !word.plain.contains(|char: char| char.is_ascii_digit()));
        if city.is_some() || !(announced || named) || !sensible {
            return None;
        }
        city = Some(name(place));
    }
    if topic == Topic::Hint && words.len() < 2 {
        return None;
    }
    let default = if topic == Topic::Forecast { When::Week } else { When::Today };
    Some(Intent::Weather {
        when: when.unwrap_or(default),
        city,
        language: language.unwrap_or(Language::English),
    })
}

/// Finds the first of the known phrases, and cuts it out of the parts.
fn take<'k, 'w, T>(
    parts: &mut Vec<&'w [Word<'w>]>,
    known: &'k [T],
    phrase: impl Fn(&T) -> &str,
) -> Option<&'k T> {
    for entry in known {
        let phrase: Vec<&str> = phrase(entry).split(' ').collect();
        for index in 0..parts.len() {
            let part = parts[index];
            let found = part.windows(phrase.len()).position(|words| {
                words.iter().zip(&phrase).all(|(word, known)| word.plain == *known)
            });
            if let Some(start) = found {
                parts.splice(index..=index, [&part[..start], &part[start + phrase.len()..]]);
                return Some(entry);
            }
        }
    }
    None
}

fn name(words: &[Word]) -> String {
    let name: Vec<&str> = words.iter().map(|word| word.written).collect();
    name.join(" ").trim_matches([',', '\'', '’']).to_string()
}

/// In small letters and without accents: many leave them out.
fn plain(word: &str) -> String {
    word.to_lowercase()
        .chars()
        .filter_map(|char| match char {
            'á' | 'à' | 'â' | 'ã' | 'ä' => Some('a'),
            'é' | 'è' | 'ê' | 'ë' => Some('e'),
            'í' | 'ì' | 'î' | 'ï' => Some('i'),
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => Some('o'),
            'ú' | 'ù' | 'û' | 'ü' => Some('u'),
            'ç' => Some('c'),
            // Combining accents, commas and apostrophes.
            '\u{300}'..='\u{36f}' | ',' | '\'' | '’' => None,
            _ => Some(char),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weather(text: &str) -> Option<(When, Option<String>)> {
        understand(text).map(|Intent::Weather { when, city, .. }| (when, city))
    }

    #[test]
    fn requests_with_a_time() {
        use When::*;
        for (text, when) in [
            // As the user wrote it.
            ("Veja a previsao do tempo para o final de semana.", Weekend),
            ("previsão do tempo para o fim de semana", Weekend),
            ("Previsão do tempo", Week),
            ("tempo", Today),
            ("Como está o tempo hoje?", Today),
            ("como vai estar o tempo amanhã", Tomorrow),
            ("Vai chover amanhã?", Tomorrow),
            ("vai chover hoje à noite?", Today),
            ("Vai fazer sol no sábado?", Day(Weekday::Sat)),
            ("previsão para sexta-feira", Day(Weekday::Fri)),
            ("qual a previsão do tempo para a próxima semana?", NextWeek),
            ("tempo semana que vem", NextWeek),
            ("previsão dos próximos dias", Week),
            ("clima", Week),
            ("weather", Week),
            ("What's the weather like today?", Today),
            ("What is the weather going to be tomorrow", Tomorrow),
            ("Will it rain this weekend?", Weekend),
            ("weather forecast for next week", NextWeek),
            ("show me the forecast for Monday, please", Day(Weekday::Mon)),
        ] {
            assert_eq!(weather(text), Some((when, None)), "{text}");
        }
    }

    #[test]
    fn requests_with_a_city() {
        use When::*;
        for (text, when, city) in [
            ("previsão do tempo em Lisboa", Week, "Lisboa"),
            ("previsão do tempo para o fim de semana em São Paulo", Weekend, "São Paulo"),
            ("previsão do tempo em São Paulo para o fim de semana", Weekend, "São Paulo"),
            ("vai chover amanhã no Rio de Janeiro?", Tomorrow, "Rio de Janeiro"),
            ("tempo Lisboa", Today, "Lisboa"),
            ("weather london", Week, "london"),
            ("weather in New York tomorrow", Tomorrow, "New York"),
            ("Will it rain in Porto Alegre on Friday?", Day(Weekday::Fri), "Porto Alegre"),
            ("weather in Lisbon, Portugal", Week, "Lisbon, Portugal"),
            ("tomorrow's weather in Berlin", Tomorrow, "Berlin"),
        ] {
            assert_eq!(weather(text), Some((when, Some(city.into()))), "{text}");
        }
    }

    #[test]
    fn anything_else_is_a_search() {
        for text in [
            "",
            " ",
            "?",
            "firefox",
            "rain",
            "chuva",
            "temperature",
            "quanto tempo falta para o Natal",
            "tempo de tela do computador em casa ontem à noite com 3 pessoas",
            "gerenciador de tempo de estudo",
            "weather in 3 days",
            "previsão do tempo hoje e amanhã",
            "train",
            "Abre a calculadora",
            "que horas são",
            "delete the weather file",
            "Mude o papel de parede",
        ] {
            assert_eq!(weather(text), None, "{text}");
        }
        assert_eq!(understand(&"weather ".repeat(1000)), None);
    }

    #[test]
    fn the_answer_is_in_the_language_of_the_request() {
        let language = |text| understand(text).map(|Intent::Weather { language, .. }| language);
        assert_eq!(language("previsao do tempo em London"), Some(Language::Portuguese));
        assert_eq!(language("weather in São Paulo"), Some(Language::English));
    }
}
