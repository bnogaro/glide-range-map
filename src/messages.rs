//! Messages for the user that can still be translated after they are written.

use std::fmt;

use jiff::civil::Date;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    Date(Date),
    /// A part of a message that has its own translation.
    Message(Box<Message>),
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<f64> for Value {
    fn from(number: f64) -> Self {
        Self::Number(number)
    }
}

impl From<usize> for Value {
    fn from(number: usize) -> Self {
        Self::Text(number.to_string())
    }
}

impl From<Date> for Value {
    fn from(date: Date) -> Self {
        Self::Date(date)
    }
}

impl From<Message> for Value {
    fn from(message: Message) -> Self {
        Self::Message(Box::new(message))
    }
}

/// The value of a message with its technical reason. No template has it.
pub const DETAIL: &str = "detail";

/// English text that remembers its template and values, so that the page can say it in another language.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub template: &'static str,
    pub values: Vec<(&'static str, Value)>,
}

impl Message {
    pub fn plain(template: &'static str) -> Self {
        Self::new(template, Vec::new())
    }

    pub fn new(template: &'static str, values: Vec<(&'static str, Value)>) -> Self {
        Self { template, values }
    }

    /// What is said, without where.
    pub fn core(&self) -> &Self {
        let inner = self.values.iter().find_map(|(name, value)| match value {
            Value::Message(message) if *name == "warning" => Some(message),
            _ => None,
        });
        inner.map_or(self, |inner| inner.core())
    }

    /// The technical reason of a failure, which the text leaves out.
    pub fn detail(&self) -> Option<&str> {
        self.core().text_of(DETAIL)
    }

    /// The text of a value, or nothing when the message has no such value.
    pub fn text_of(&self, name: &str) -> Option<&str> {
        self.values.iter().find(|(known, _)| *known == name).and_then(|(_, value)| match value {
            Value::Text(text) => Some(text.as_str()),
            _ => None,
        })
    }
}

impl fmt::Display for Message {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&fill(self.template, &self.values))
    }
}

/// Why something could not be done, in words for the user.
#[derive(Debug)]
pub enum Error {
    Refused(Message),
    /// The chart may be fine, but nobody has said yet where it lies.
    UnknownChart(Message),
    /// The site answers, and has no such file.
    NotPublished(Message),
    File {
        path: String,
        source: std::io::Error,
    },
}

impl Error {
    pub fn plain(template: &'static str) -> Self {
        Self::Refused(Message::plain(template))
    }

    pub fn new(template: &'static str, values: Vec<(&'static str, Value)>) -> Self {
        Self::Refused(Message::new(template, values))
    }

    /// For `map_err`, because the system's own errors do not name the file.
    pub fn on(path: &std::path::Path) -> impl FnOnce(std::io::Error) -> Self {
        let path = path.display().to_string();
        |source| Self::File { path, source }
    }

    pub fn is_missing_file(&self) -> bool {
        matches!(self, Self::File { source, .. } if source.kind() == std::io::ErrorKind::NotFound)
    }

    /// The reason, in words that help the user, ready to be translated. What only helps to repair this program is its
    /// `detail`.
    pub fn message(&self) -> Message {
        match self {
            Self::Refused(message) | Self::UnknownChart(message) | Self::NotPublished(message) => message.clone(),
            Self::File { path, source } => {
                let name =
                    std::path::Path::new(path).file_name().map_or(path.as_str().into(), |name| name.to_string_lossy());
                let values = vec![("file", name.as_ref().into()), (DETAIL, format!("{path}: {source}").into())];
                let template = match source.kind() {
                    std::io::ErrorKind::NotFound => "{file}: this file or its folder does not exist",
                    std::io::ErrorKind::StorageFull => "{file}: there is no room left on the disk",
                    _ => {
                        "{file}: it cannot be opened or written. Close it if another program has it open, then try again"
                    }
                };
                Message::new(template, values)
            }
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = self.message();
        message.fmt(out)?;
        message.detail().map_or(Ok(()), |detail| write!(out, " ({detail})"))
    }
}

impl std::error::Error for Error {}

/// Replace each `{name}` or `{name:format}` by its value. A name without a value stays as it is written.
pub fn fill(template: &str, values: &[(&str, Value)]) -> String {
    let mut text = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let Some(length) = rest[start..].find('}') else { break };
        text.push_str(&rest[..start]);
        let field = &rest[start + 1..start + length];
        let (name, format) = field.split_once(':').unwrap_or((field, ""));
        match values.iter().find(|(known, _)| *known == name) {
            Some((_, value)) => text.push_str(&written(value, format)),
            None => text.push_str(&rest[start..=start + length]),
        }
        rest = &rest[start + length + 1..];
    }
    text + rest
}

fn written(value: &Value, format: &str) -> String {
    match value {
        Value::Text(text) => text.clone(),
        Value::Message(message) => message.to_string(),
        Value::Date(date) => date.strftime(format).to_string(),
        Value::Number(number) if format == ".0f" => format!("{number:.0}"),
        Value::Number(number) => short(*number),
    }
}

/// A number with at most six significant digits, and no useless zeros.
pub fn short(number: f64) -> String {
    const DIGITS: i32 = 6;
    if number == 0.0 || !number.is_finite() {
        return if number == 0.0 { "0".to_owned() } else { number.to_string() };
    }
    let scientific = format!("{number:.*e}", DIGITS as usize - 1);
    let (digits, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let without_zeros = |text: &str| {
        if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text.to_owned() }
    };
    if (-4..DIGITS).contains(&exponent) {
        return without_zeros(&format!("{number:.*}", (DIGITS - 1 - exponent) as usize));
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{sign}{:02}", without_zeros(digits), exponent.abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_numbers_have_no_useless_zeros() {
        for (number, text) in [
            (0.0, "0"),
            (5.0, "5"),
            (2.5, "2.5"),
            (-1.25, "-1.25"),
            (12.345_678, "12.3457"),
            (100_000.0, "100000"),
            (999_999.6, "1e+06"),
            (0.000_1, "0.0001"),
            (0.000_012_5, "1.25e-05"),
        ] {
            assert_eq!(short(number), text);
        }
    }

    #[test]
    fn values_are_written_in_their_format() {
        let date = jiff::civil::date(2026, 11, 26);
        let values = [("n", Value::from(20.5)), ("who", "Sisteron".into()), ("date", date.into())];
        assert_eq!(fill("{who}: {n:.0f} m, {n:g}", &values), "Sisteron: 20 m, 20.5");
        assert_eq!(fill("le {date:%d/%m/%Y}", &values), "le 26/11/2026");
        assert_eq!(fill("{unknown} {who", &values), "{unknown} {who");
    }

    #[test]
    fn a_file_error_names_its_file() {
        let error = std::fs::read("nowhere.cup").map_err(Error::on("nowhere.cup".as_ref())).unwrap_err();
        assert!(error.is_missing_file());
        assert!(error.message().to_string().starts_with("nowhere.cup: "));
    }
}
