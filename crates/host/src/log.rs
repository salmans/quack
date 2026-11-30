use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tokio::fs::{File, OpenOptions};
use tokio::io::AsyncWriteExt;

use crate::error::Error;
use crate::event::Entry;

pub(crate) const FORMAT: u64 = 2;
const HEADER: &str = "session.json";
const EVENTS: &str = "events.jsonl";

/// What a session is over, written once when it is created.
#[derive(Debug, Serialize, Deserialize)]
pub struct Header {
    format: u64,
    id: Id,
    created: Created,
    workspace: PathBuf,
    pub(crate) component: PathBuf,
}

/// A random (version 4) UUID, lowercase and hyphenated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct Id(String);

/// A moment, written as RFC 3339 in UTC to the second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Created(SystemTime);

#[derive(Deserialize)]
struct Version {
    format: u64,
}

impl Header {
    pub(crate) fn new(workspace: &Path, component: &Path) -> Result<Self, Error> {
        Ok(Self {
            format: FORMAT,
            id: Id::new()?,
            created: Created::now(),
            workspace: workspace.to_owned(),
            component: component.to_owned(),
        })
    }

    /// The header of the session in `dir`, read without replaying its log.
    pub async fn read(dir: &Path) -> Result<Self, Error> {
        read_header(&dir.join(HEADER)).await
    }

    pub fn id(&self) -> &str {
        self.id.as_str()
    }

    pub fn created(&self) -> SystemTime {
        self.created.0
    }

    /// The root of the code under review.
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
}

impl Id {
    fn new() -> Result<Self, Error> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|e| Error::Setup(format!("no randomness: {e}")))?;
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let groups = [
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..],
        ];
        Ok(Self(groups.join("-")))
    }

    fn parse(text: String) -> Option<Self> {
        let bytes = text.as_bytes();
        let shaped = bytes.len() == 36
            && bytes.iter().enumerate().all(|(i, b)| match i {
                8 | 13 | 18 | 23 => *b == b'-',
                _ => b.is_ascii_digit() || (b'a'..=b'f').contains(b),
            });
        let random = shaped && bytes[14] == b'4' && b"89ab".contains(&bytes[19]);
        random.then_some(Self(text))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let refusal = format!("not a lowercase version 4 UUID: {text}");
        Self::parse(text).ok_or_else(|| serde::de::Error::custom(refusal))
    }
}

impl Created {
    // To the second, as it is written, so a header reads back equal to the one created.
    fn now() -> Self {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        Self(UNIX_EPOCH + Duration::from_secs(seconds))
    }
}

impl Serialize for Created {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&humantime::format_rfc3339_seconds(self.0))
    }
}

impl<'de> Deserialize<'de> for Created {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        humantime::parse_rfc3339(&text)
            .map(Created)
            .map_err(serde::de::Error::custom)
    }
}

/// A session read from its directory and not yet replayed.
pub(crate) struct Recorded {
    pub(crate) header: Header,
    pub(crate) entries: Vec<Entry>,
    events: PathBuf,
    // Bytes up to the end of the last whole line.
    whole: u64,
}

impl Recorded {
    pub(crate) async fn read(dir: &Path) -> Result<Self, Error> {
        let header = read_header(&dir.join(HEADER)).await?;
        let events = dir.join(EVENTS);
        let bytes = tokio::fs::read(&events)
            .await
            .map_err(|e| Error::io(&events, e))?;
        let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let entries = bytes[..whole]
            .split_inclusive(|b| *b == b'\n')
            .enumerate()
            .map(|(index, line)| {
                serde_json::from_slice(line).map_err(|e| Error::Corrupt {
                    path: events.clone(),
                    line: index + 1,
                    reason: e.to_string(),
                })
            })
            .collect::<Result<Vec<Entry>, Error>>()?;
        Ok(Self {
            header,
            entries,
            events,
            whole: whole as u64,
        })
    }

    /// Opens the log for appending. A last line without its newline is a write a crash cut
    /// short; its outcome was never handed back, so it is cut off.
    pub(crate) async fn resume(self) -> Result<(Header, Log), Error> {
        let fail = |e| Error::io(&self.events, e);
        let file = OpenOptions::new()
            .append(true)
            .open(&self.events)
            .await
            .map_err(fail)?;
        if file.metadata().await.map_err(fail)?.len() > self.whole {
            file.set_len(self.whole).await.map_err(fail)?;
            file.sync_all().await.map_err(fail)?;
        }
        let log = Log {
            path: self.events,
            file,
            entries: self.entries,
        };
        Ok((self.header, log))
    }
}

async fn read_header(path: &Path) -> Result<Header, Error> {
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|e| Error::io(path, e))?;
    let corrupt = |e: serde_json::Error| Error::Corrupt {
        path: path.to_owned(),
        line: e.line(),
        reason: e.to_string(),
    };
    let version: Version = serde_json::from_slice(&bytes).map_err(corrupt)?;
    if version.format != FORMAT {
        return Err(Error::Format {
            path: path.to_owned(),
            found: version.format,
        });
    }
    serde_json::from_slice(&bytes).map_err(corrupt)
}

/// The append-only file of a session's events, and the events it holds.
pub(crate) struct Log {
    path: PathBuf,
    file: File,
    entries: Vec<Entry>,
}

impl Log {
    /// Writes an empty log, then the header, which marks the session as whole.
    pub(crate) async fn create(dir: &Path, header: &Header) -> Result<Self, Error> {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| Error::io(dir, e))?;
        let path = dir.join(EVENTS);
        let file = fresh(dir, &path).await?;
        file.sync_all().await.map_err(|e| Error::io(&path, e))?;
        let header_path = dir.join(HEADER);
        let mut text = serde_json::to_vec_pretty(header).map_err(|e| encoding(&header_path, e))?;
        text.push(b'\n');
        let mut header_file = fresh(dir, &header_path).await?;
        let fail = |e| Error::io(&header_path, e);
        header_file.write_all(&text).await.map_err(fail)?;
        header_file.sync_all().await.map_err(fail)?;
        Ok(Self {
            path,
            file,
            entries: Vec::new(),
        })
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Appends an entry and returns once it is on disk.
    pub(crate) async fn append(&mut self, entry: Entry) -> Result<(), Error> {
        let mut line = serde_json::to_vec(&entry).map_err(|e| encoding(&self.path, e))?;
        line.push(b'\n');
        let fail = |e| Error::io(&self.path, e);
        self.file.write_all(&line).await.map_err(fail)?;
        self.file.flush().await.map_err(fail)?;
        self.file.sync_data().await.map_err(fail)?;
        self.entries.push(entry);
        Ok(())
    }
}

async fn fresh(dir: &Path, path: &Path) -> Result<File, Error> {
    OpenOptions::new()
        .append(true)
        .create_new(true)
        .open(path)
        .await
        .map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => Error::Exists(dir.to_owned()),
            _ => Error::io(path, e),
        })
}

fn encoding(path: &Path, error: serde_json::Error) -> Error {
    Error::Io {
        path: path.to_owned(),
        reason: format!("could not encode: {error}"),
    }
}

/// A rendering of a log value for a person reading an error.
pub(crate) fn show(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|e| format!("<unencodable: {e}>"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::exports::quack::skill::session::{Action, Effect};
    use crate::bindings::quack::workspace::files::{Failure, Span};
    use crate::bindings::quack::workspace::history::Refusal;
    use crate::event::{Act, Call, Done, Outcome};
    use crate::files::{LineCount, Lines};
    use crate::history::Git;
    use crate::read::{Answered, Read};

    fn call(tool: &str, reads: Vec<Read>, outcome: Outcome<Result<String, String>>) -> Entry {
        Entry::Call(Done {
            event: Call {
                tool: tool.into(),
                args: "{}".into(),
            },
            reads,
            outcome,
        })
    }

    fn command(name: &str) -> Entry {
        Entry::Act(Done {
            event: Act {
                action: Action::Command(name.into()),
            },
            reads: Vec::new(),
            outcome: Outcome::Returned(Ok(vec![Effect::Notice(name.into())])),
        })
    }

    fn count(path: &str, returned: Result<u32, Failure>) -> Read {
        Read::LineCount(Answered {
            question: LineCount { path: path.into() },
            returned,
        })
    }

    fn lines(path: &str, first: u32, last: u32, returned: &[&str]) -> Read {
        let span = Span {
            path: path.into(),
            first,
            last,
        };
        Read::Lines(Answered {
            question: Lines { span },
            returned: Ok(returned.iter().map(|line| (*line).to_owned()).collect()),
        })
    }

    fn git(args: &[&str], returned: Result<String, Refusal>) -> Read {
        let args = args.iter().map(|arg| (*arg).to_owned()).collect();
        Read::Git(Answered {
            question: Git { args },
            returned,
        })
    }

    fn line(entry: &Entry) -> String {
        serde_json::to_string(entry).unwrap()
    }

    #[test]
    fn entries_are_one_readable_line() {
        assert_eq!(
            line(&call("count", vec![], Outcome::Returned(Ok("1".into())))),
            r#"{"call":{"tool":"count","args":"{}","reads":[],"returned":{"Ok":"1"}}}"#
        );
        assert_eq!(
            line(&call(
                "trap",
                vec![],
                Outcome::Trapped("unreachable".into())
            )),
            r#"{"call":{"tool":"trap","args":"{}","reads":[],"trapped":"unreachable"}}"#
        );
        assert_eq!(
            line(&command("go")),
            r#"{"act":{"action":{"Command":"go"},"reads":[],"returned":{"Ok":[{"Notice":"go"}]}}}"#
        );
    }

    #[test]
    fn a_read_is_kept_under_its_import_name() {
        let reads = vec![
            count("a.rs", Ok(3)),
            count("b.rs", Err(Failure::Missing)),
            lines("a.rs", 1, 2, &["one", "two"]),
            git(&["log", "-1"], Ok("commit\n".into())),
            git(&["status"], Err(Refusal::NotARepository)),
        ];
        assert_eq!(
            line(&call("plan", reads, Outcome::Returned(Ok("ok".into())))),
            concat!(
                r#"{"call":{"tool":"plan","args":"{}","reads":["#,
                r#"{"line-count":{"path":"a.rs","returned":{"Ok":3}}},"#,
                r#"{"line-count":{"path":"b.rs","returned":{"Err":"Missing"}}},"#,
                r#"{"read":{"path":"a.rs","first":1,"last":2,"returned":{"Ok":["one","two"]}}},"#,
                r#"{"git":{"args":["log","-1"],"returned":{"Ok":"commit\n"}}},"#,
                r#"{"git":{"args":["status"],"returned":{"Err":"NotARepository"}}}"#,
                r#"],"returned":{"Ok":"ok"}}}"#
            )
        );
    }

    #[test]
    fn entries_read_back_as_written() {
        for entry in [
            call("count", vec![], Outcome::Returned(Err("no".into()))),
            call("trap", vec![], Outcome::Trapped("unreachable".into())),
            call(
                "plan",
                vec![
                    count("a.rs", Err(Failure::OutOfRange(3))),
                    lines("a.rs", 2, 2, &["two"]),
                    git(&["diff"], Err(Refusal::Failed("fatal".into()))),
                ],
                Outcome::Returned(Ok("ok".into())),
            ),
            command("go"),
        ] {
            assert_eq!(serde_json::from_str::<Entry>(&line(&entry)).unwrap(), entry);
        }
    }

    #[test]
    fn header_is_pretty_json_with_a_utc_time() {
        let header = Header::new(Path::new("/ws"), Path::new("/c.wasm")).unwrap();
        let text = serde_json::to_string_pretty(&header).unwrap();
        assert!(
            text.starts_with("{\n  \"format\": 2,\n  \"id\": \""),
            "{text}"
        );
        let created = serde_json::to_value(&header).unwrap()["created"].clone();
        assert!(created.as_str().unwrap().ends_with('Z'), "{created}");
    }

    #[test]
    fn a_new_id_is_a_version_4_uuid() {
        for _ in 0..64 {
            let id = Id::new().unwrap();
            assert_eq!(Id::parse(id.as_str().to_owned()), Some(id));
        }
    }

    #[test]
    fn an_id_that_is_no_version_4_uuid_is_refused() {
        for text in [
            "914d69b260b3368c",
            "6F9619FF-8B86-4011-B42D-00C04FC964FF",
            "6f9619ff-8b86-1011-b42d-00c04fc964ff",
            "6f9619ff-8b86-4011-742d-00c04fc964ff",
            "6f9619ff8b86-4011-b42d-00c04fc964ff-",
        ] {
            let json = format!("\"{text}\"");
            assert!(serde_json::from_str::<Id>(&json).is_err(), "{text}");
        }
        let good = "\"6f9619ff-8b86-4011-b42d-00c04fc964ff\"";
        assert!(serde_json::from_str::<Id>(good).is_ok());
    }
}
