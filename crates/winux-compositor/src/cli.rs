//! Command-line arguments.

use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct Args {
    /// Shell command started once the compositor is ready.
    pub command: Option<String>,
    /// Stop after this long; used by automated tests.
    pub exit_after: Option<Duration>,
    /// Chosen by the screen if it is missing.
    pub scale: Option<f64>,
    /// How many screens to simulate.
    pub outputs: usize,
    pub xwayland: bool,
    /// Settings to use instead of the user's own.
    #[cfg(feature = "test-input")]
    pub config: Option<std::path::PathBuf>,
    #[cfg(feature = "test-input")]
    pub input_script: Option<std::path::PathBuf>,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            command: None,
            exit_after: None,
            scale: None,
            outputs: 1,
            xwayland: true,
            #[cfg(feature = "test-input")]
            config: None,
            #[cfg(feature = "test-input")]
            input_script: None,
        }
    }
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut args = args.into_iter();
    while let Some(option) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{option} needs a value"));
        match option.as_str() {
            "--command" => parsed.command = Some(value()?),
            "--exit-after" => {
                let seconds = value()?
                    .parse()
                    .map_err(|_| "--exit-after needs a whole number of seconds".to_string())?;
                parsed.exit_after = Some(Duration::from_secs(seconds));
            }
            "--scale" => {
                let scale = value()?
                    .parse()
                    .ok()
                    .filter(|scale| (0.5..=4.0).contains(scale))
                    .ok_or("--scale needs a number from 0.5 to 4")?;
                parsed.scale = Some(scale);
            }
            "--outputs" => {
                parsed.outputs = value()?
                    .parse()
                    .ok()
                    .filter(|count| (1..=4).contains(count))
                    .ok_or("--outputs needs a number from 1 to 4")?;
            }
            #[cfg(feature = "test-input")]
            "--config" => parsed.config = Some(value()?.into()),
            #[cfg(feature = "test-input")]
            "--input-script" => parsed.input_script = Some(value()?.into()),
            "--no-xwayland" => parsed.xwayland = false,
            _ => return Err(format!("unknown option {option}")),
        }
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Args, String> {
        parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn no_arguments_gives_defaults() {
        assert_eq!(p(&[]), Ok(Args::default()));
    }

    #[test]
    fn reads_every_option() {
        assert_eq!(
            p(&[
                "--command",
                "foot -e top",
                "--exit-after",
                "8",
                "--scale",
                "1.5",
                "--outputs",
                "2",
                "--no-xwayland"
            ]),
            Ok(Args {
                command: Some("foot -e top".into()),
                exit_after: Some(Duration::from_secs(8)),
                scale: Some(1.5),
                outputs: 2,
                xwayland: false,
                ..Args::default()
            })
        );
    }

    #[test]
    fn rejects_bad_input_naming_the_option() {
        for bad in [
            &["--scale", "0"][..],
            &["--scale", "NaN"],
            &["--scale", "9"],
            &["--exit-after", "-1"],
            &["--outputs", "0"],
            &["--outputs", "5"],
            &["--command"],
            &["--wat"],
        ] {
            let err = p(bad).unwrap_err();
            assert!(err.contains(bad[0]), "{bad:?} gave {err:?}");
        }
    }
}
