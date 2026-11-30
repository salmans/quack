use std::{collections::HashMap, time::Duration};

use serde_json::Value;

use crate::SessionId;

/// What the agent did, as a UI needs it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A turn began; the session it belongs to, the tools the agent has, and the model it runs
    /// as the CLI names it, when the CLI says.
    Init {
        session: SessionId,
        tools: Vec<String>,
        model: Option<String>,
    },
    /// The next piece of the agent's reply.
    Text(String),
    /// The block of text the pieces belonged to is complete; text after it is a new block.
    TextEnded,
    /// A call, once its arguments are complete. `name` is as the agent sees it, e.g. `Read` or
    /// `mcp__skill__show`; `input` is the arguments as a JSON object.
    ToolCalled {
        id: String,
        name: String,
        input: String,
    },
    ToolFinished {
        id: String,
        name: String,
        failed: bool,
    },
    /// The agent's permission rules refused a call; its `ToolFinished` follows, failed.
    ToolDenied {
        id: String,
        name: String,
        reason: String,
    },
    TurnEnded(TurnEnd),
    /// A line this crate does not understand, kept whole.
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnEnd {
    pub outcome: Outcome,
    pub duration: Duration,
    pub usage: Usage,
    pub cost: Cost,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Completed,
    Interrupted,
    Failed(String),
}

/// Tokens spent in one turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

/// US dollars as the agent reports them; notional on a subscription.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    pub turn: f64,
    pub session: f64,
}

/// Turns stdout lines into events; remembers the blocks of the message under way, and tool
/// names between a call and its result.
#[derive(Default)]
pub(crate) struct Parser {
    blocks: HashMap<u64, Block>,
    calls: HashMap<String, String>,
}

/// A content block of the message under way, by what its end announces.
enum Block {
    Text,
    Tool {
        id: String,
        name: String,
        input: String,
    },
}

impl Parser {
    pub(crate) fn parse(&mut self, line: &str) -> Vec<Event> {
        serde_json::from_str(line)
            .ok()
            .and_then(|value| self.understand(&value))
            .unwrap_or_else(|| vec![Event::Unknown(line.to_owned())])
    }

    fn understand(&mut self, line: &Value) -> Option<Vec<Event>> {
        match line["type"].as_str()? {
            "system" => system(line),
            "stream_event" => self.stream(&line["event"]),
            "user" => Some(self.results(line)),
            "result" => Some(vec![Event::TurnEnded(turn_end(line)?)]),
            "assistant" | "rate_limit_event" | "control_response" => Some(vec![]),
            _ => None,
        }
    }

    fn stream(&mut self, event: &Value) -> Option<Vec<Event>> {
        match event["type"].as_str()? {
            "content_block_delta" => {
                let delta = &event["delta"];
                match delta["type"].as_str()? {
                    "text_delta" => Some(vec![Event::Text(text(&delta["text"])?)]),
                    "input_json_delta" => {
                        let partial = delta["partial_json"].as_str()?;
                        if let Some(Block::Tool { input, .. }) =
                            self.blocks.get_mut(&event["index"].as_u64()?)
                        {
                            input.push_str(partial);
                        }
                        Some(vec![])
                    }
                    _ => Some(vec![]),
                }
            }
            "content_block_start" => {
                let index = event["index"].as_u64()?;
                let block = &event["content_block"];
                let opened = match block["type"].as_str()? {
                    "text" => Some(Block::Text),
                    "tool_use" => Some(Block::Tool {
                        id: text(&block["id"])?,
                        name: text(&block["name"])?,
                        input: String::new(),
                    }),
                    _ => None,
                };
                if let Some(opened) = opened {
                    self.blocks.insert(index, opened);
                }
                Some(vec![])
            }
            "content_block_stop" => {
                let ended = self.blocks.remove(&event["index"].as_u64()?);
                Some(ended.map(|block| self.end(block)).into_iter().collect())
            }
            "message_start" => {
                self.blocks.clear();
                Some(vec![])
            }
            "message_delta" | "message_stop" => Some(vec![]),
            _ => None,
        }
    }

    fn end(&mut self, block: Block) -> Event {
        match block {
            Block::Text => Event::TextEnded,
            Block::Tool { id, name, input } => {
                self.calls.insert(id.clone(), name.clone());
                let input = match input.trim() {
                    "" => "{}".to_owned(),
                    _ => input,
                };
                Event::ToolCalled { id, name, input }
            }
        }
    }

    fn results(&mut self, line: &Value) -> Vec<Event> {
        let blocks = line["message"]["content"].as_array().into_iter().flatten();
        blocks
            .filter(|block| block["type"] == "tool_result")
            .filter_map(|block| {
                let id = text(&block["tool_use_id"])?;
                let name = self.calls.remove(&id).unwrap_or_default();
                let failed = block["is_error"] == true;
                Some(Event::ToolFinished { id, name, failed })
            })
            .collect()
    }
}

fn system(line: &Value) -> Option<Vec<Event>> {
    match line["subtype"].as_str()? {
        "init" => {
            let session = line["session_id"].as_str()?.parse().ok()?;
            let tools = line["tools"]
                .as_array()?
                .iter()
                .map(text)
                .collect::<Option<_>>()?;
            let model = text(&line["model"]);
            Some(vec![Event::Init {
                session,
                tools,
                model,
            }])
        }
        "permission_denied" => Some(vec![Event::ToolDenied {
            id: text(&line["tool_use_id"])?,
            name: text(&line["tool_name"])?,
            reason: text(&line["message"])?,
        }]),
        "status" | "thinking_tokens" => Some(vec![]),
        _ => None,
    }
}

fn turn_end(line: &Value) -> Option<TurnEnd> {
    let session = line["total_cost_usd"].as_f64()?;
    let (usage, turn) = match line["model_usage_since_last_result"].as_object() {
        Some(models) => models
            .values()
            .fold((Usage::default(), 0.0), |(usage, cost), model| {
                let count = |field: &str| model[field].as_u64().unwrap_or(0);
                let usage = Usage {
                    input: usage.input + count("inputTokens"),
                    output: usage.output + count("outputTokens"),
                    cache_read: usage.cache_read + count("cacheReadInputTokens"),
                    cache_write: usage.cache_write + count("cacheCreationInputTokens"),
                };
                (usage, cost + model["costUSD"].as_f64().unwrap_or(0.0))
            }),
        None => {
            let count = |field: &str| line["usage"][field].as_u64().unwrap_or(0);
            let usage = Usage {
                input: count("input_tokens"),
                output: count("output_tokens"),
                cache_read: count("cache_read_input_tokens"),
                cache_write: count("cache_creation_input_tokens"),
            };
            (usage, session)
        }
    };
    Some(TurnEnd {
        outcome: outcome(line)?,
        duration: Duration::from_millis(line["duration_ms"].as_u64()?),
        usage,
        cost: Cost { turn, session },
    })
}

fn outcome(line: &Value) -> Option<Outcome> {
    let subtype = line["subtype"].as_str()?;
    if subtype == "success" && line["is_error"] != true {
        return Some(Outcome::Completed);
    }
    if line["terminal_reason"]
        .as_str()
        .is_some_and(|reason| reason.starts_with("aborted"))
    {
        return Some(Outcome::Interrupted);
    }
    let errors: Vec<&str> = line["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let reason = match (errors.is_empty(), line["result"].as_str()) {
        (false, _) => errors.join("; "),
        (true, Some(result)) => result.to_owned(),
        (true, None) => subtype.to_owned(),
    };
    Some(Outcome::Failed(reason))
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SESSION: &str = include_str!("../fixtures/session.jsonl");
    const RESUME: &str = include_str!("../fixtures/resume.jsonl");
    const INTERRUPT: &str = include_str!("../fixtures/interrupt.jsonl");
    const DENIED: &str = include_str!("../fixtures/denied.jsonl");
    const UNKNOWN_SESSION: &str = include_str!("../fixtures/unknown-session.jsonl");

    fn events(lines: &str) -> Vec<Event> {
        let mut parser = Parser::default();
        lines.lines().flat_map(|line| parser.parse(line)).collect()
    }

    fn ends(events: &[Event]) -> Vec<&TurnEnd> {
        events
            .iter()
            .filter_map(|event| match event {
                Event::TurnEnded(end) => Some(end),
                _ => None,
            })
            .collect()
    }

    /// The events of the `n`th turn, counting from zero.
    fn turn(events: &[Event], n: usize) -> &[Event] {
        let mut bounds = events.split_inclusive(|event| matches!(event, Event::TurnEnded(_)));
        bounds.nth(n).unwrap()
    }

    fn reply(events: &[Event]) -> String {
        events
            .iter()
            .filter_map(|event| match event {
                Event::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    fn result(fields: Value) -> String {
        let mut line = json!({
            "type": "result",
            "subtype": "success",
            "is_error": false,
            "duration_ms": 1200,
            "total_cost_usd": 0.5,
            "usage": {"input_tokens": 3, "output_tokens": 4},
        });
        for (key, value) in fields.as_object().unwrap() {
            line[key] = value.clone();
        }
        line.to_string()
    }

    fn outcome_of(line: &str) -> Outcome {
        match Parser::default().parse(line).as_slice() {
            [Event::TurnEnded(end)] => end.outcome.clone(),
            other => panic!("not a turn end: {other:?}"),
        }
    }

    #[test]
    fn the_captured_lines_are_all_understood() {
        for fixture in [SESSION, RESUME, INTERRUPT, DENIED, UNKNOWN_SESSION] {
            let unknown: Vec<_> = events(fixture)
                .into_iter()
                .filter(|event| matches!(event, Event::Unknown(_)))
                .collect();
            assert_eq!(unknown, []);
        }
    }

    #[test]
    fn each_turn_starts_with_init_and_ends_with_its_result() {
        let events = events(SESSION);
        assert_eq!(ends(&events).len(), 4);
        for n in 0..4 {
            let turn = turn(&events, n);
            let session = "5534565d-8141-425e-b48c-6819417a4dee".parse().unwrap();
            let tools = [
                "Glob",
                "Grep",
                "Read",
                "mcp__review__record_finding",
                "mcp__review__show",
            ];
            let init = Event::Init {
                session,
                tools: tools.map(String::from).into(),
                model: Some("claude-haiku-5-5".to_string()),
            };
            assert_eq!(turn.first(), Some(&init));
            assert!(
                matches!(turn.last(), Some(Event::TurnEnded(end)) if end.outcome == Outcome::Completed)
            );
        }
    }

    #[test]
    fn the_text_deltas_make_the_reply() {
        let events = events(SESSION);
        assert_eq!(
            reply(turn(&events, 0)),
            "I displayed `parse_line` (src/parser.rs:2-7) with the narration. It splits a \
             \"key=value\" line at the first `=` and returns both halves as owned Strings."
        );
    }

    #[test]
    fn each_tool_call_is_called_and_finishes_under_one_id_and_name() {
        let events = events(SESSION);
        let calls: Vec<_> = turn(&events, 0)
            .iter()
            .filter_map(|event| match event {
                Event::ToolCalled { id, name, .. } => {
                    Some(("call", id.as_str(), name.as_str(), false))
                }
                Event::ToolFinished { id, name, failed } => Some(("finish", id, name, *failed)),
                _ => None,
            })
            .collect();
        assert_eq!(
            calls,
            [
                ("call", "toolu_01MShZzZuE7gMsHVZkHJ5XyT", "Grep", false),
                ("finish", "toolu_01MShZzZuE7gMsHVZkHJ5XyT", "Grep", false),
                ("call", "toolu_01G8xXUjMZ9pvbFg5dfC6dbL", "Read", false),
                ("finish", "toolu_01G8xXUjMZ9pvbFg5dfC6dbL", "Read", false),
                (
                    "call",
                    "toolu_019kiYxMaPXby2UAebJTBrTx",
                    "mcp__review__show",
                    false
                ),
                (
                    "finish",
                    "toolu_019kiYxMaPXby2UAebJTBrTx",
                    "mcp__review__show",
                    false
                ),
            ]
        );
    }

    #[test]
    fn a_call_carries_its_whole_input_as_the_assistant_message_has_it() {
        let events = events(SESSION);
        let inputs: Vec<(String, Value)> = turn(&events, 0)
            .iter()
            .filter_map(|event| match event {
                Event::ToolCalled { name, input, .. } => {
                    Some((name.clone(), serde_json::from_str(input).unwrap()))
                }
                _ => None,
            })
            .collect();
        let assistant: Vec<(String, Value)> = SESSION
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .take_while(|line| line["type"] != "result")
            .filter(|line| line["type"] == "assistant")
            .flat_map(|line| line["message"]["content"].as_array().cloned().unwrap())
            .filter(|block| block["type"] == "tool_use")
            .map(|block| {
                (
                    block["name"].as_str().unwrap().into(),
                    block["input"].clone(),
                )
            })
            .collect();
        assert_eq!(inputs.len(), 3);
        assert_eq!(inputs, assistant);
        assert_eq!(inputs[0].1["pattern"], "fn parse_line");
    }

    #[test]
    fn a_call_is_announced_once_when_its_block_stops() {
        let lines = [
            json!({"type": "stream_event", "event": {"type": "message_start", "message": {}}}),
            json!({"type": "stream_event", "event": {"type": "content_block_start", "index": 0,
                "content_block": {"type": "tool_use", "id": "t1", "name": "Glob", "input": {}}}}),
            json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0,
                "delta": {"type": "input_json_delta", "partial_json": "{\"pattern\": "}}}),
            json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0,
                "delta": {"type": "input_json_delta", "partial_json": "\"**/*.rs\"}"}}}),
            json!({"type": "stream_event", "event": {"type": "content_block_stop", "index": 0}}),
        ];
        let mut parser = Parser::default();
        let events: Vec<Vec<Event>> = lines
            .iter()
            .map(|line| parser.parse(&line.to_string()))
            .collect();
        assert!(events[..4].iter().all(Vec::is_empty), "{events:?}");
        assert_eq!(
            events[4],
            [Event::ToolCalled {
                id: "t1".into(),
                name: "Glob".into(),
                input: r#"{"pattern": "**/*.rs"}"#.into(),
            }]
        );
    }

    #[test]
    fn each_text_block_ends_with_text_ended_and_thinking_does_not() {
        let events = events(SESSION);
        let last = turn(&events, 3);
        let tail: Vec<_> = last
            .iter()
            .filter(|event| matches!(event, Event::TextEnded | Event::TurnEnded(_)))
            .collect();
        assert!(matches!(
            tail.as_slice(),
            [Event::TextEnded, Event::TurnEnded(_)]
        ));
    }

    #[test]
    fn two_text_blocks_in_a_row_are_told_apart() {
        let stream = |event: Value| json!({"type": "stream_event", "event": event}).to_string();
        let start = |index: u64| {
            stream(json!({"type": "content_block_start", "index": index,
                          "content_block": {"type": "text", "text": ""}}))
        };
        let delta = |index: u64, text: &str| {
            stream(json!({"type": "content_block_delta", "index": index,
                          "delta": {"type": "text_delta", "text": text}}))
        };
        let stop = |index: u64| stream(json!({"type": "content_block_stop", "index": index}));
        let lines = [
            start(0),
            delta(0, "One."),
            stop(0),
            start(1),
            delta(1, "Two."),
            stop(1),
        ];
        assert_eq!(
            events(&lines.join("\n")),
            [
                Event::Text("One.".into()),
                Event::TextEnded,
                Event::Text("Two.".into()),
                Event::TextEnded,
            ]
        );
    }

    #[test]
    fn a_call_without_arguments_has_an_empty_object() {
        let mut parser = Parser::default();
        let start = json!({"type": "stream_event", "event": {"type": "content_block_start",
            "index": 2, "content_block": {"type": "tool_use", "id": "t", "name": "x", "input": {}}}});
        let stop =
            json!({"type": "stream_event", "event": {"type": "content_block_stop", "index": 2}});
        parser.parse(&start.to_string());
        assert!(matches!(
            parser.parse(&stop.to_string()).as_slice(),
            [Event::ToolCalled { input, .. }] if input == "{}"
        ));
    }

    #[test]
    fn a_turn_end_carries_this_turns_usage_and_cost() {
        let events = events(SESSION);
        let second = ends(&events)[1];
        assert_eq!(second.duration, Duration::from_millis(3101));
        assert_eq!(
            second.usage,
            Usage {
                input: 4,
                output: 355,
                cache_read: 14648,
                cache_write: 482
            }
        );
        assert!((second.cost.turn - 0.00042078).abs() < 1e-9);
        assert!((second.cost.session - 0.00101119).abs() < 1e-9);
    }

    #[test]
    fn an_interrupted_turn_ends_interrupted_and_the_next_completes() {
        let events = events(INTERRUPT);
        let ends = ends(&events);
        assert_eq!(ends[0].outcome, Outcome::Interrupted);
        assert_eq!(ends[0].usage.output, 200);
        assert_eq!(ends[1].outcome, Outcome::Completed);
        assert_eq!(reply(turn(&events, 1)), "PONG");
    }

    #[test]
    fn a_denied_call_is_reported_then_finishes_failed() {
        let events = events(DENIED);
        let id = "toolu_01MgEUxghfHU4FatYGvBmZGg";
        let at = |wanted: &dyn Fn(&Event) -> bool| events.iter().position(wanted).unwrap();
        let denied = at(
            &|event| matches!(event, Event::ToolDenied { id: i, name, .. } if i == id && name == "Read"),
        );
        let finished = at(
            &|event| matches!(event, Event::ToolFinished { id: i, failed: true, .. } if i == id),
        );
        assert!(denied < finished);
    }

    #[test]
    fn a_resume_of_an_unknown_session_fails_with_the_agents_message() {
        let events = events(UNKNOWN_SESSION);
        assert_eq!(
            ends(&events)[0].outcome,
            Outcome::Failed(
                "No conversation found with session ID: 00000000-1111-4222-8333-444444444444"
                    .into()
            )
        );
    }

    #[test]
    fn a_result_without_per_turn_figures_uses_its_own_usage() {
        let events = Parser::default().parse(&result(json!({})));
        let end = ends(&events)[0];
        assert_eq!(
            end.usage,
            Usage {
                input: 3,
                output: 4,
                ..Usage::default()
            }
        );
        assert_eq!(
            end.cost,
            Cost {
                turn: 0.5,
                session: 0.5
            }
        );
    }

    #[test]
    fn an_error_result_fails_with_its_errors_or_its_text() {
        let errors = result(
            json!({"subtype": "error_during_execution", "is_error": true, "errors": ["a", "b"]}),
        );
        assert_eq!(outcome_of(&errors), Outcome::Failed("a; b".into()));
        let text = result(json!({"is_error": true, "result": "API Error: 500"}));
        assert_eq!(outcome_of(&text), Outcome::Failed("API Error: 500".into()));
        let bare = result(json!({"subtype": "error_max_turns", "is_error": true}));
        assert_eq!(outcome_of(&bare), Outcome::Failed("error_max_turns".into()));
    }

    #[test]
    fn a_line_that_is_not_json_is_kept_whole() {
        let line = "Warning: something went sideways";
        assert_eq!(Parser::default().parse(line), [Event::Unknown(line.into())]);
    }

    #[test]
    fn a_line_of_an_unknown_type_is_kept_whole() {
        for line in [
            json!({"type": "brand_new"}),
            json!({"type": "system", "subtype": "hook_started"}),
            json!({"type": "stream_event", "event": {"type": "ping"}}),
            json!({"type": "result", "subtype": "success"}),
            json!({"type": "system", "subtype": "init", "session_id": "not-a-uuid", "tools": []}),
        ] {
            let line = line.to_string();
            assert_eq!(
                Parser::default().parse(&line),
                [Event::Unknown(line.clone())]
            );
        }
    }
}
