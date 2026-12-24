//! A tool whose arguments are a type: its description and schema for a manifest, and a call's
//! arguments decoded.

use std::fmt;

use schemars::generate::SchemaSettings;
use schemars::transform::RecursiveTransform;
use schemars::{JsonSchema, Schema};
use serde::de::DeserializeOwned;
use serde_json::Value;
use serde_json::error::Category;

use crate::Closing;
use crate::tools::{Manner, Tool};

/// Why a call's arguments are not the tool's.
#[derive(Debug, PartialEq, Eq)]
pub enum Misfit {
    /// They are not JSON.
    Malformed { tool: &'static str, problem: String },
    /// They are JSON that does not fit the tool's schema.
    Arguments { tool: &'static str, problem: String },
}

impl fmt::Display for Misfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { tool, problem } => write!(
                f,
                "The arguments to {tool} are not valid JSON ({problem}). \
                 Send one JSON object that matches the tool's schema."
            ),
            Self::Arguments { tool, problem } => write!(
                f,
                "The arguments to {tool} do not fit its schema: {} \
                 Call {tool} again with each field as its schema describes it.",
                Closing(problem)
            ),
        }
    }
}

/// The tool as a manifest lists it: the type's doc comment is the description, and its fields
/// are the schema.
pub fn describe<T: JsonSchema>(name: &str, manner: Manner) -> Tool {
    let mut schema = SchemaSettings::draft2020_12()
        .with(|settings| settings.inline_subschemas = true)
        .with_transform(RecursiveTransform(unwrap))
        .into_generator()
        .into_root_schema_for::<T>();
    let description = schema.remove("description");
    schema.remove("$schema");
    schema.remove("title");
    Tool {
        name: name.into(),
        description: description
            .and_then(|text| text.as_str().map(String::from))
            .unwrap_or_default(),
        schema: schema.to_value().to_string(),
        manner,
    }
}

/// A call's arguments decoded into the tool's type, with nothing given read as no arguments.
pub fn decode<T: DeserializeOwned>(tool: &'static str, args: &str) -> Result<T, Misfit> {
    let args = if args.trim().is_empty() { "{}" } else { args };
    let mut json = serde_json::Deserializer::from_str(args);
    let decoded = serde_path_to_error::deserialize(&mut json).map_err(|error| {
        let path = error.path().to_string();
        let problem = plain(error.inner());
        match error.inner().classify() {
            Category::Data => Misfit::Arguments {
                tool,
                problem: match path.as_str() {
                    "." => problem,
                    _ => format!("{path}: {problem}"),
                },
            },
            Category::Io | Category::Syntax | Category::Eof => Misfit::Malformed { tool, problem },
        }
    })?;
    json.end().map_err(|error| Misfit::Malformed {
        tool,
        problem: plain(&error),
    })?;
    Ok(decoded)
}

// A doc comment's line breaks are not breaks in the description.
fn unwrap(schema: &mut Schema) {
    if let Some(Value::String(text)) = schema.get_mut("description") {
        *text = text.replace('\n', " ");
    }
}

// serde_json's message without the position it appends.
fn plain(error: &serde_json::Error) -> String {
    let text = error.to_string();
    let position = format!(" at line {} column {}", error.line(), error.column());
    text.strip_suffix(&position).unwrap_or(&text).to_owned()
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    /// Says a word
    /// so many times.
    #[derive(Debug, PartialEq, Deserialize, JsonSchema)]
    struct Say {
        /// The word,
        /// as written.
        word: String,
        #[serde(default)]
        times: u32,
    }

    #[test]
    fn a_type_describes_its_tool() {
        let tool = describe::<Say>("say", Manner::Reads);
        assert_eq!((&*tool.name, tool.manner), ("say", Manner::Reads));
        assert_eq!(tool.description, "Says a word so many times.");
        let schema: Value = serde_json::from_str(&tool.schema).unwrap();
        assert_eq!(schema["required"], serde_json::json!(["word"]));
        let word = &schema["properties"]["word"]["description"];
        assert_eq!(word, "The word, as written.");
        assert_eq!(schema.get("title"), None);
    }

    #[test]
    fn arguments_decode_or_say_what_does_not_fit() {
        let say = |args| decode::<Say>("say", args).map_err(|misfit| misfit.to_string());
        let once = Say {
            word: "a".into(),
            times: 1,
        };
        assert_eq!(say(r#"{"word": "a", "times": 1}"#), Ok(once));
        let missing = say("").unwrap_err();
        assert!(missing.contains("missing field `word`"), "{missing}");
        let wrong = say(r#"{"word": "a", "times": "b"}"#).unwrap_err();
        assert!(wrong.contains("times: invalid type"), "{wrong}");
        for text in ["{", r#"{"word": "a"} more"#] {
            let broken = say(text).unwrap_err();
            assert!(broken.contains("are not valid JSON"), "{broken}");
        }
    }
}
