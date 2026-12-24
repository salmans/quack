//! The web imports: a page, fetched by `curl`, and a search, made by what the session was given for
//! it. A site or a search engine learns whatever is in the address or the query, so the gate
//! judges both before anything is sent, the lookup of the site's name included.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::timeout;
use url::{Host, Url};

use crate::bindings::quack::workspace::web::{Found, Page, Refusal};
use crate::files::Workspace;
use crate::permit::Gate;
use crate::read::{Answered, Import, Read};

/// The program that fetches a page.
const CLIENT: &str = "curl";
/// How long a page may take, and a search.
const PATIENCE: Duration = Duration::from_secs(20);
const SEARCH: Duration = Duration::from_secs(60);
/// The most bytes of an answer read, its headers included.
const ANSWER: u64 = 2 * 1024 * 1024;
/// How often a site may send a request on.
const MOVES: usize = 5;
/// The longest address and query sent, in characters, which the owner can still read whole.
const ADDRESS: usize = 500;
const QUERY: usize = 300;
/// What of quack's environment the client is given: where it is, and whom it trusts.
const KEPT: [&str; 4] = ["PATH", "CURL_CA_BUNDLE", "SSL_CERT_FILE", "SSL_CERT_DIR"];

/// Searches the web for a query the owner has agreed to; a failure is a sentence.
pub type Finder = Arc<
    dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<Found, String>> + Send>> + Send + Sync,
>;

/// `web.fetch`: the page at an address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Fetch {
    pub(crate) address: String,
}

/// `web.search`: what a search of the web finds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Search {
    pub(crate) query: String,
}

impl Import for Fetch {
    const NAME: &'static str = "fetch";

    type Answer = Result<Page, Refusal>;

    async fn answer(&self, workspace: &Workspace) -> Self::Answer {
        let resolve = async |host: &str| {
            let found = tokio::net::lookup_host((host, 443)).await?;
            Ok(found.map(|at| at.ip()).collect())
        };
        fetch(CLIENT.as_ref(), resolve, workspace.gate(), &self.address).await
    }

    fn read(answered: Answered<Self>) -> Read {
        Read::Fetch(answered)
    }

    fn of(read: &Read) -> Option<&Answered<Self>> {
        match read {
            Read::Fetch(answered) => Some(answered),
            _ => None,
        }
    }
}

impl Import for Search {
    const NAME: &'static str = "search";

    type Answer = Result<Found, Refusal>;

    async fn answer(&self, workspace: &Workspace) -> Self::Answer {
        let query = plain(&self.query).map_err(Refusal::NotAllowed)?;
        workspace.gate().seek(&query).await?;
        let Some(finder) = workspace.finder() else {
            return Err(Refusal::Failed("Nothing here searches the web.".into()));
        };
        match timeout(SEARCH, finder(query)).await {
            Ok(found) => found.map_err(Refusal::Failed),
            Err(_) => Err(too_slow(SEARCH)),
        }
    }

    fn read(answered: Answered<Self>) -> Read {
        Read::Search(answered)
    }

    fn of(read: &Read) -> Option<&Answered<Self>> {
        match read {
            Read::Search(answered) => Some(answered),
            _ => None,
        }
    }
}

/// An `https` address of a site known by name, as it is sent: written in ASCII, without a
/// sign-in, a port or a fragment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Address {
    url: Url,
    host: String,
}

impl Address {
    /// The address, or a sentence saying why it is not one that is opened.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let url = Url::parse(text.trim())
            .map_err(|why| format!("\"{text}\" is not a whole address: {why}."))?;
        Self::of(url)
    }

    /// Where the site sends a request for this address on to.
    fn moved(&self, location: &str) -> Result<Self, String> {
        let url = self.url.join(location);
        Self::of(url.map_err(|why| format!("The site sent the request on to nowhere: {why}."))?)
    }

    fn of(mut url: Url) -> Result<Self, String> {
        url.set_fragment(None);
        let wrong = |why: &str| Err(format!("The address {url} is not opened: {why}."));
        if url.scheme() != "https" {
            return wrong("only addresses that start with https:// are");
        }
        if !url.username().is_empty() || url.password().is_some() {
            return wrong("it carries a sign-in");
        }
        if url.port().is_some() {
            return wrong("it names a port");
        }
        let host = match url.host() {
            Some(Host::Domain(host)) => host.to_owned(),
            _ => return wrong("it names a machine by number and not a site by name"),
        };
        let last = host
            .trim_end_matches('.')
            .rsplit('.')
            .next()
            .unwrap_or_default();
        if !host.contains('.') || host.ends_with('.') || LOCAL.contains(&last) {
            return wrong("it is no site of the public web");
        }
        if url.as_str().chars().count() > ADDRESS {
            return Err(format!(
                "The address is longer than {ADDRESS} characters, more than the owner is asked to \
                 read, so it is not opened."
            ));
        }
        Ok(Self { url, host })
    }

    pub(crate) fn host(&self) -> &str {
        &self.host
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.url.fmt(f)
    }
}

/// The last labels of names that networks of one's own use.
const LOCAL: [&str; 9] = [
    "localhost",
    "local",
    "localdomain",
    "internal",
    "intranet",
    "lan",
    "home",
    "corp",
    "arpa",
];

/// A query as it is sent, with each run of blanks one space, so that the owner sees all of it; or
/// a sentence saying why it is not sent.
fn plain(query: &str) -> Result<String, String> {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.is_empty() {
        return Err("The search says nothing to look for.".into());
    }
    if query.chars().count() > QUERY {
        return Err(format!(
            "The search is longer than {QUERY} characters, more than the owner is asked to read. \
             Say it shorter."
        ));
    }
    match query.chars().find(|c| unseen(*c)) {
        Some(c) => Err(format!(
            "The search has a character the owner would not see, U+{:04X}. Leave it out.",
            u32::from(c)
        )),
        None => Ok(query),
    }
}

/// Whether a character shows as nothing, or changes the order the others show in.
fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// Whether an address is on the public internet, and not the owner's machine or network.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => public_v6(ip),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a, b, c) == (192, 0, 0)
        || (a, b, c) == (192, 88, 99)
        || (a == 198 && (b == 18 || b == 19)))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let within = ip.segments();
    // A network without IPv4 reaches it through these, with the IPv4 address in the last half.
    if within[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        let [.., a, b, c, d] = ip.octets();
        return public_v4(Ipv4Addr::new(a, b, c, d));
    }
    let global = within[0] & 0xe000 == 0x2000;
    let tunnel = within[0] == 0x2002 || (within[0] == 0x2001 && within[1] < 0x200);
    let example = (within[0] == 0x2001 && within[1] == 0xdb8) || within[0] == 0x3fff;
    global && !tunnel && !example
}

/// An answer of a site: its status, the headers that matter, and what of the body was read.
#[derive(Debug, PartialEq, Eq)]
struct Answer {
    status: u16,
    location: Option<String>,
    kind: String,
    body: Vec<u8>,
}

impl Answer {
    /// Reads what the client printed, which is each answer's headers and then the last's body.
    fn parse(mut printed: &[u8]) -> Option<Self> {
        loop {
            let end = printed.windows(4).position(|four| four == b"\r\n\r\n")?;
            let head = String::from_utf8_lossy(&printed[..end]).into_owned();
            printed = &printed[end + 4..];
            let mut lines = head.split("\r\n");
            let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
            if (100..200).contains(&status) {
                continue;
            }
            let headers: Vec<(&str, &str)> =
                lines.filter_map(|line| line.split_once(':')).collect();
            let header = |name: &str| {
                let found = headers
                    .iter()
                    .find(|(own, _)| own.eq_ignore_ascii_case(name));
                found.map(|(_, value)| value.trim().to_owned())
            };
            let kind = header("content-type").unwrap_or_default();
            return Some(Self {
                status,
                location: header("location"),
                kind: kind
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase(),
                body: printed.to_vec(),
            });
        }
    }

    fn page(self, address: &Address, cut: bool) -> Result<Page, Refusal> {
        if !(200..300).contains(&self.status) {
            return Err(Refusal::Status(self.status));
        }
        let text = self.kind.starts_with("text/")
            || ["json", "xml", "javascript", "toml", "yaml"]
                .iter()
                .any(|kind| self.kind.starts_with("application/") && self.kind.ends_with(kind));
        if !text {
            return Err(Refusal::NotText(self.kind));
        }
        Ok(Page {
            address: address.to_string(),
            kind: self.kind,
            text: String::from_utf8_lossy(&self.body).into_owned(),
            cut,
        })
    }
}

async fn fetch(
    client: &OsStr,
    resolve: impl AsyncFn(&str) -> io::Result<Vec<IpAddr>>,
    gate: &Gate,
    address: &str,
) -> Result<Page, Refusal> {
    let mut address = Address::parse(address).map_err(Refusal::NotAllowed)?;
    gate.visit(&address).await?;
    for _ in 0..=MOVES {
        let host = address.host();
        let ips = resolve(host)
            .await
            .map_err(|error| Refusal::Failed(format!("{host} was not found: {error}.")))?;
        if ips.is_empty() || !ips.iter().copied().all(public) {
            return Err(Refusal::NotAllowed(format!(
                "{host} is on the owner's own machine or network, which the web tools do not reach."
            )));
        }
        let (answer, cut) = get(client, &address, &ips).await?;
        let next = match (&answer.location, answer.status) {
            (Some(location), 301 | 302 | 303 | 307 | 308) => address.moved(location),
            _ => return answer.page(&address, cut),
        };
        let next = next.map_err(Refusal::NotAllowed)?;
        if next.host() != address.host() {
            gate.visit(&next).await?;
        }
        address = next;
    }
    Err(Refusal::Failed(format!(
        "The site sent the request on more than {MOVES} times."
    )))
}

/// One GET, sent to these addresses whatever the site's name leads to by now, and whether its
/// answer was cut.
async fn get(client: &OsStr, address: &Address, ips: &[IpAddr]) -> Result<(Answer, bool), Refusal> {
    let ips: Vec<String> = ips.iter().map(IpAddr::to_string).collect();
    let args: Vec<OsString> = vec![
        // Must come first: the owner's own configuration of the client may hold a sign-in.
        "--disable".into(),
        "--silent".into(),
        "--show-error".into(),
        "--globoff".into(),
        "--include".into(),
        "--proto".into(),
        "=https".into(),
        "--noproxy".into(),
        "*".into(),
        "--max-time".into(),
        PATIENCE.as_secs().to_string().into(),
        "--resolve".into(),
        format!("{}:443:{}", address.host(), ips.join(",")).into(),
        "--url".into(),
        address.to_string().into(),
    ];
    let kept = KEPT
        .iter()
        .filter_map(|name| Some((name, std::env::var_os(name)?)));
    let mut child = Command::new(client)
        .args(args)
        .env_clear()
        .envs(kept)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| {
            let name = client.to_string_lossy();
            Refusal::Failed(match error.kind() {
                io::ErrorKind::NotFound => {
                    format!("The program {name}, which opens pages, is not installed.")
                }
                _ => format!("{name} could not be started: {error}."),
            })
        })?;
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(Refusal::Failed("The page could not be read.".into()));
    };
    let unread =
        |error: io::Error| Refusal::Failed(format!("The page could not be read: {error}."));
    let read = async {
        let mut printed = Vec::new();
        let mut message = String::new();
        let mut most = stdout.take(ANSWER + 1);
        let mut said = stderr.take(4 * 1024);
        let body = async {
            let read = most.read_to_end(&mut printed).await;
            let cut = printed.len() as u64 > ANSWER;
            if cut {
                // It would wait for good to print the rest.
                child.start_kill()?;
            }
            read.map(|_| cut)
        };
        let (cut, _) = tokio::join!(body, said.read_to_string(&mut message));
        let cut = cut.map_err(unread)?;
        let succeeded = child.wait().await.map_err(unread)?.success() || cut;
        Ok((printed, message, cut, succeeded))
    };
    let (mut printed, message, cut, succeeded) = timeout(PATIENCE + Duration::from_secs(5), read)
        .await
        .map_err(|_| too_slow(PATIENCE))??;
    if !succeeded {
        let message = message.trim();
        return Err(match message.starts_with("curl: (28)") {
            true => too_slow(PATIENCE),
            false => Refusal::Failed(message.to_owned()),
        });
    }
    printed.truncate(usize::try_from(ANSWER).unwrap_or(usize::MAX));
    let answer = Answer::parse(&printed);
    let answer =
        answer.ok_or_else(|| Refusal::Failed("The site's answer makes no sense.".into()))?;
    Ok((answer, cut))
}

fn too_slow(patience: Duration) -> Refusal {
    Refusal::TooSlow(u32::try_from(patience.as_secs()).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests;
