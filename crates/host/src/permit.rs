//! What the owner lets the agent reach. The host judges every path, git command and forge request
//! of a component here, in the functions that are the component's only way out of its sandbox.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::Serialize;
use tokio::sync::oneshot;

use crate::bindings::quack::workspace::types::Failure;
use crate::bindings::quack::workspace::web::Refusal;
use crate::web::Address;

/// What the owner lets the agent reach, from session to session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permissions {
    /// The files under review.
    pub code: Leave,
    /// Files anywhere else.
    pub outside: Leave,
    /// Directories outside the workspace that are read without asking.
    pub folders: Vec<PathBuf>,
    /// The files no agent is given, wherever they are.
    pub secrets: Secrets,
    pub git: Switch,
    pub github: Switch,
    pub web: Consent,
    /// Sites whose pages are opened without asking.
    pub sites: Sites,
}

/// Whether files are read freely, once the owner has said yes, or not at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    Given,
    Asked,
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    On,
    Off,
}

/// Whether pages and searches of the web are asked about each time, or refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    Asked,
    Refused,
}

/// Sites the owner trusts with whatever an address says, each by its whole host name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sites(Vec<String>);

/// Globs for the names of files and directories that are kept from the agent, without regard to
/// case. One without a slash holds at any depth, and a directory is kept with all it holds.
#[derive(Debug, Clone)]
pub struct Secrets {
    patterns: Vec<String>,
    set: GlobSet,
}

/// What the agent wants of a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    Read,
    /// Search a directory, or list the files in it.
    Search,
}

/// The owner's answer to a request. A session's grant is made with [`Permit::grant`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    Yes,
    No,
}

/// What the owner is asked to let the agent have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    Path {
        path: PathBuf,
        /// The directory that leave for the session, or for good, would cover, unless that would
        /// be the owner's home or more.
        folder: Option<PathBuf>,
        want: Want,
    },
    /// The page at this address, which the site is told whole.
    Page(String),
    /// A search of the web for this text, which the search engine is told whole.
    Search(String),
}

/// What the owner was asked about, as the access file has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Thing {
    Path(PathBuf),
    Page(String),
    Search(String),
}

impl Thing {
    /// Whether a yes to this is one to the other: a directory searched gives the text of the files
    /// in it.
    fn covers(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Path(own), Self::Path(other)) => other.starts_with(own),
            _ => self == other,
        }
    }
}

impl Wanted {
    fn thing(&self) -> Thing {
        match self {
            Self::Path { path, .. } => Thing::Path(path.clone()),
            Self::Page(address) => Thing::Page(address.clone()),
            Self::Search(query) => Thing::Search(query.clone()),
        }
    }
}

/// Something the agent waits for the owner's leave to have.
#[derive(Debug)]
pub struct Request {
    pub wanted: Wanted,
    reply: oneshot::Sender<Answer>,
}

impl Request {
    pub fn allow(self) {
        // Whoever asked may have been interrupted since.
        let _heard = self.reply.send(Answer::Yes);
    }

    pub fn refuse(self) {
        let _heard = self.reply.send(Answer::No);
    }

    /// Whether nobody waits for the answer any more.
    pub fn stale(&self) -> bool {
        self.reply.is_closed()
    }
}

/// Where requests for the owner's leave go.
pub type Asker = Arc<dyn Fn(Request) + Send + Sync>;

/// The permissions in force in a session, and what was granted for as long as it runs. Its clones
/// are the same permit.
#[derive(Debug, Clone, Default)]
pub struct Permit {
    held: Arc<Mutex<Held>>,
}

#[derive(Debug, Default)]
struct Held {
    standing: Permissions,
    granted: Vec<PathBuf>,
}

/// What a component's reads pass: the permit, and whether the owner can be asked.
#[derive(Clone, Default)]
pub(crate) struct Gate {
    permit: Permit,
    asker: Option<Asker>,
    /// What the owner was asked through this gate, and what they said, which holds for all
    /// that is read through it.
    asked: Arc<Mutex<Vec<(Thing, Answer)>>>,
}

/// How a path stands before anyone is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    Given,
    Asked,
    /// Refused, as a path outside the workspace.
    Outside,
    Refused,
    Kept,
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            code: Leave::Given,
            outside: Leave::Asked,
            folders: Vec::new(),
            secrets: Secrets::default(),
            git: Switch::On,
            github: Switch::On,
            web: Consent::Asked,
            sites: Sites::default(),
        }
    }
}

impl Secrets {
    /// Files whose names say they hold credentials.
    const USUAL: [&'static str; 20] = [
        ".env",
        ".env.local",
        ".env.*.local",
        ".env.development",
        ".env.staging",
        ".env.production",
        "*.pem",
        "*.p12",
        "*.pfx",
        "*.key",
        "id_rsa",
        "id_ecdsa",
        "id_ed25519",
        ".ssh",
        ".aws",
        ".gnupg",
        ".netrc",
        ".git-credentials",
        "credentials.json",
        "*-sa-key.json",
    ];

    /// The patterns in `patterns`, or a sentence saying which is wrong.
    pub fn new(patterns: Vec<String>) -> Result<Self, String> {
        let mut set = GlobSetBuilder::new();
        for pattern in &patterns {
            let wrong = |why: &str| format!("\"{pattern}\" is not a pattern for files: {why}.");
            if pattern.is_empty() || pattern.starts_with(['/', '!', ':']) {
                return Err(wrong("it must be a name or a relative path"));
            }
            for held in ["", "/**"] {
                let glob = GlobBuilder::new(&format!("**/{pattern}{held}"))
                    .case_insensitive(true)
                    .literal_separator(true)
                    .build()
                    .map_err(|error| wrong(&error.kind().to_string()))?;
                set.add(glob);
            }
        }
        let set = set.build().map_err(|error| format!("{error}."))?;
        Ok(Self { patterns, set })
    }

    pub fn patterns(&self) -> &[String] {
        &self.patterns
    }

    pub(crate) fn hold(&self, path: &Path) -> bool {
        self.set.is_match(path)
    }

    /// Git's pathspecs that leave these files out.
    pub(crate) fn pathspecs(&self) -> Vec<String> {
        let both = |pattern: &String| {
            ["", "/**"].map(|held| format!(":(top,exclude,glob,icase)**/{pattern}{held}"))
        };
        self.patterns.iter().flat_map(both).collect()
    }
}

impl Default for Secrets {
    fn default() -> Self {
        let usual = Self::USUAL.map(str::to_owned).to_vec();
        // Every usual pattern is a glob, which a test holds it to.
        Self::new(usual).unwrap_or_else(|_| Self {
            patterns: Vec::new(),
            set: GlobSet::empty(),
        })
    }
}

impl PartialEq for Secrets {
    fn eq(&self, other: &Self) -> bool {
        self.patterns == other.patterns
    }
}

impl Eq for Secrets {}

impl Sites {
    /// These sites, or a sentence saying which is none.
    pub fn new(sites: Vec<String>) -> Result<Self, String> {
        let wrong = sites.iter().find(|site| {
            !named(site)
                || !Address::parse(&format!("https://{site}/")).is_ok_and(|a| a.host() == **site)
        });
        match wrong {
            Some(wrong) => Err(format!(
                "\"{wrong}\" is not a site. Give its whole name in small letters, such as docs.rs; \
                 a site's subdomains are sites of their own."
            )),
            None => Ok(Self(sites)),
        }
    }

    pub fn names(&self) -> &[String] {
        &self.0
    }

    fn hold(&self, address: &Address) -> bool {
        self.0.iter().any(|site| site == address.host())
    }
}

/// Whether a site is written in the characters of a host name.
fn named(site: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-';
    site.chars().all(plain)
}

impl Permit {
    /// Puts these permissions in force from now on.
    pub fn set(&self, permissions: Permissions) {
        self.held().standing = permissions;
    }

    /// Lets the agent read this directory, or file, for as long as the session runs.
    pub fn grant(&self, path: PathBuf) {
        let mut held = self.held();
        if !held.granted.contains(&path) {
            held.granted.push(path);
        }
    }

    /// What was granted while the session ran.
    pub fn granted(&self) -> Vec<PathBuf> {
        self.held().granted.clone()
    }

    /// Takes back what was granted while the session ran.
    pub fn revoke(&self) {
        self.held().granted.clear();
    }

    pub(crate) fn standing(&self) -> Permissions {
        self.held().standing.clone()
    }

    /// Whether the agent may have what this request is for without the owner being asked.
    pub fn covers(&self, root: &Path, request: &Request) -> bool {
        let held = self.held();
        match &request.wanted {
            Wanted::Path { path, .. } => held.judge(root, path) == Standing::Given,
            Wanted::Page(address) => {
                Address::parse(address).is_ok_and(|address| held.trusts(&address))
            }
            Wanted::Search(_) => false,
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Held {
    fn judge(&self, root: &Path, path: &Path) -> Standing {
        if self.keeps(root, path) {
            return Standing::Kept;
        }
        let mut open = self.standing.folders.iter().chain(&self.granted);
        if open.any(|folder| path.starts_with(folder)) {
            return Standing::Given;
        }
        let inside = path.starts_with(root);
        let leave = match inside {
            true => self.standing.code,
            false => self.standing.outside,
        };
        match (leave, inside) {
            (Leave::Given, _) => Standing::Given,
            (Leave::Asked, _) => Standing::Asked,
            (Leave::Refused, true) => Standing::Refused,
            (Leave::Refused, false) => Standing::Outside,
        }
    }

    fn trusts(&self, address: &Address) -> bool {
        self.standing.web == Consent::Asked && self.standing.sites.hold(address)
    }

    // Under the root only the part below it counts, so that where the workspace lies does not
    // keep all of it.
    fn keeps(&self, root: &Path, path: &Path) -> bool {
        self.standing
            .secrets
            .hold(path.strip_prefix(root).unwrap_or(path))
    }
}

impl Gate {
    pub(crate) fn new(permit: Permit, asker: Option<Asker>) -> Self {
        Self {
            permit,
            asker,
            asked: Arc::default(),
        }
    }

    pub(crate) fn permit(&self) -> &Permit {
        &self.permit
    }

    pub(crate) fn asked(&self) -> Vec<(Thing, Answer)> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn keeps(&self, root: &Path, path: &Path) -> bool {
        self.permit.held().keeps(root, path)
    }

    /// Lets the agent have the path or says why not, asking the owner where they are to be asked.
    pub(crate) async fn pass(&self, root: &Path, path: &Path, want: Want) -> Result<(), Failure> {
        let standing = self.permit.held().judge(root, path);
        match standing {
            Standing::Given => return Ok(()),
            Standing::Kept => return Err(Failure::Kept),
            Standing::Outside => return Err(Failure::OutsideWorkspace),
            Standing::Refused => return Err(Failure::Refused),
            Standing::Asked => {}
        }
        let wanted = Wanted::Path {
            path: path.to_owned(),
            folder: covering(path, std::env::home_dir().as_deref()),
            want,
        };
        match self.ask(wanted).await {
            Answer::Yes => Ok(()),
            Answer::No => Err(Failure::Refused),
        }
    }

    /// Lets the agent open the page, once the owner agrees or as one of a site they trust.
    pub(crate) async fn visit(&self, address: &Address) -> Result<(), Refusal> {
        self.connected()?;
        if self.permit.held().trusts(address) {
            return Ok(());
        }
        self.agreed(Wanted::Page(address.to_string())).await
    }

    /// Lets the agent search the web for this, once the owner agrees.
    pub(crate) async fn seek(&self, query: &str) -> Result<(), Refusal> {
        self.connected()?;
        self.agreed(Wanted::Search(query.to_owned())).await
    }

    fn connected(&self) -> Result<(), Refusal> {
        match self.permit.held().standing.web {
            Consent::Asked => Ok(()),
            Consent::Refused => Err(Refusal::NotAllowed(
                "The owner has turned the web off in /permissions.".into(),
            )),
        }
    }

    async fn agreed(&self, wanted: Wanted) -> Result<(), Refusal> {
        match self.ask(wanted).await {
            Answer::Yes => Ok(()),
            Answer::No => Err(Refusal::Refused),
        }
    }

    /// The owner's answer, which is no where nobody can ask them. A yes holds for as long as the
    /// gate does.
    async fn ask(&self, wanted: Wanted) -> Answer {
        let thing = wanted.thing();
        let agreed =
            |(asked, answer): (Thing, Answer)| answer == Answer::Yes && asked.covers(&thing);
        if self.asked().into_iter().any(agreed) {
            return Answer::Yes;
        }
        let Some(asker) = &self.asker else {
            return Answer::No;
        };
        let (reply, answer) = oneshot::channel();
        asker(Request { wanted, reply });
        // An answer that never comes is a no.
        let answer = answer.await.unwrap_or(Answer::No);
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((thing, answer));
        answer
    }
}

impl fmt::Debug for Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Gate")
            .field("permit", &self.permit)
            .field("asks", &self.asker.is_some())
            .finish()
    }
}

/// What a project's own directory holds.
const MARKERS: [&str; 7] = [
    "Cargo.toml",
    "package.json",
    "go.mod",
    "pyproject.toml",
    "setup.py",
    "pom.xml",
    ".git",
];

/// The directory a grant for `path` covers: the project it is in, or its own directory where none
/// is found; and none when that holds the owner's home.
fn covering(path: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let own = match path.is_dir() {
        true => path,
        false => path.parent()?,
    };
    let narrow = |dir: &Path| dir.parent().is_some() && !home.is_some_and(|h| h.starts_with(dir));
    let project = own
        .ancestors()
        .take_while(|dir| narrow(dir))
        .find(|dir| MARKERS.iter().any(|marker| dir.join(marker).exists()));
    project
        .or_else(|| narrow(own).then_some(own))
        .map(Path::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets(patterns: &[&str]) -> Secrets {
        Secrets::new(patterns.iter().map(|p| (*p).to_owned()).collect()).unwrap()
    }

    #[test]
    fn a_secret_is_kept_by_its_name_at_any_depth_with_all_a_directory_holds() {
        let usual = Secrets::default();
        assert_eq!(usual.patterns().len(), Secrets::USUAL.len());
        for kept in [
            ".env",
            "app/.ENV",
            "a/b/server.pem",
            "/home/me/.ssh/config",
            "x/.aws/a/b",
        ] {
            assert!(usual.hold(Path::new(kept)), "{kept}");
        }
        for given in [".env.example", "src/env.rs", "src/keys.rs", "ssh/config"] {
            assert!(!usual.hold(Path::new(given)), "{given}");
        }
        let own = secrets(&["config/*.yml"]);
        assert!(own.hold(Path::new("app/config/db.yml")));
        assert!(!own.hold(Path::new("app/config/x/db.yml")));
        for wrong in ["", "/etc", "!x", "a[", ":x"] {
            assert!(Secrets::new(vec![wrong.into()]).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_path_is_judged_by_secrets_then_grants_then_where_it_lies() {
        let root = Path::new("/ws");
        let mut held = Held::default();
        let judge = |held: &Held, path: &str| held.judge(root, Path::new(path));
        assert_eq!(judge(&held, "/ws/src/a.rs"), Standing::Given);
        assert_eq!(judge(&held, "/lib/src/a.rs"), Standing::Asked);
        assert_eq!(judge(&held, "/wsx/a.rs"), Standing::Asked);
        held.granted.push("/lib".into());
        assert_eq!(judge(&held, "/lib/src/a.rs"), Standing::Given);
        assert_eq!(judge(&held, "/lib/.env"), Standing::Kept);
        assert_eq!(judge(&held, "/library/a.rs"), Standing::Asked);
        held.standing.outside = Leave::Refused;
        held.standing.code = Leave::Asked;
        assert_eq!(judge(&held, "/other"), Standing::Outside);
        assert_eq!(judge(&held, "/ws/src/a.rs"), Standing::Asked);
        held.standing.code = Leave::Refused;
        assert_eq!(judge(&held, "/ws/src/a.rs"), Standing::Refused);
        // The workspace's own place does not keep it.
        let root = Path::new("/home/.ssh/ws");
        assert_eq!(held.judge(root, &root.join("a.rs")), Standing::Refused);
    }

    #[tokio::test]
    async fn the_owner_is_asked_only_where_someone_can_ask_them() {
        let root = Path::new("/ws");
        let path = Path::new("/lib/a.rs");
        let pass = async |gate: &Gate| gate.pass(root, path, Want::Read).await;
        let permit = Permit::default();
        assert_eq!(
            pass(&Gate::new(permit.clone(), None)).await,
            Err(Failure::Refused)
        );
        let yes: Asker = Arc::new(|request: Request| request.allow());
        let gate = Gate::new(permit.clone(), Some(yes));
        assert_eq!(pass(&gate).await, Ok(()));
        assert_eq!(pass(&gate).await, Ok(()));
        assert_eq!(gate.asked(), [(Thing::Path(path.to_owned()), Answer::Yes)]);
        let no: Asker = Arc::new(|request: Request| request.refuse());
        let dropped: Asker = Arc::new(drop);
        for asker in [no, dropped] {
            let gate = Gate::new(permit.clone(), Some(asker));
            assert_eq!(pass(&gate).await, Err(Failure::Refused));
        }
        // One yes covers one call; a grant covers the session.
        permit.grant("/lib".into());
        assert_eq!(pass(&Gate::new(permit.clone(), None)).await, Ok(()));
        permit.revoke();
        assert_eq!(pass(&Gate::new(permit, None)).await, Err(Failure::Refused));
    }

    #[test]
    fn a_grant_covers_the_project_a_file_is_in() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("dep-1.0");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("src/lib.rs"), "").unwrap();
        let covered = |path: &Path| covering(path, Some(Path::new("/home/me")));
        let file = project.join("src/lib.rs");
        assert_eq!(covered(&file), Some(project.join("src")));
        std::fs::write(project.join("Cargo.toml"), "").unwrap();
        assert_eq!(covered(&file), Some(project.clone()));
        assert_eq!(covered(&project), Some(project));
        for wide in ["/", "/home", "/home/me", "/home/me/.zshrc"] {
            assert_eq!(covered(Path::new(wide)), None, "{wide}");
        }
        let near = covered(Path::new("/home/me/x/a.rs"));
        assert_eq!(near, Some("/home/me/x".into()));
    }

    #[tokio::test]
    async fn a_page_is_asked_about_unless_its_very_site_is_trusted_and_a_search_always() {
        let page = Address::parse("https://docs.rs/serde").unwrap();
        let other = Address::parse("https://evil.docs.rs/serde").unwrap();
        let permit = Permit::default();
        let shut = Gate::new(permit.clone(), None);
        assert_eq!(shut.visit(&page).await, Err(Refusal::Refused));
        permit.set(Permissions {
            sites: Sites::new(vec!["docs.rs".into()]).unwrap(),
            ..Permissions::default()
        });
        assert_eq!(shut.visit(&page).await, Ok(()));
        assert_eq!(shut.visit(&other).await, Err(Refusal::Refused));
        assert_eq!(shut.seek("docs.rs").await, Err(Refusal::Refused));
        let yes: Asker = Arc::new(|request: Request| request.allow());
        let open = Gate::new(permit.clone(), Some(yes));
        assert_eq!(open.visit(&other).await, Ok(()));
        assert_eq!(open.seek("serde").await, Ok(()));
        let asked = [
            Thing::Page("https://evil.docs.rs/serde".into()),
            Thing::Search("serde".into()),
        ];
        assert_eq!(open.asked(), asked.map(|thing| (thing, Answer::Yes)));
        // Turned off, the web is off for a trusted site too.
        permit.set(Permissions {
            web: Consent::Refused,
            ..permit.standing()
        });
        for refused in [open.visit(&page).await, open.seek("serde").await] {
            assert!(
                matches!(refused, Err(Refusal::NotAllowed(why)) if why.contains("turned the web off"))
            );
        }
    }

    #[test]
    fn a_site_is_a_whole_host_name() {
        for wrong in [
            "",
            "Docs.rs",
            "docs.rs/x",
            "*.rs",
            "https://docs.rs",
            "docs.rs:8",
            "a@docs.rs",
            "localhost",
            "10.0.0.1",
        ] {
            assert!(Sites::new(vec![wrong.into()]).is_err(), "{wrong:?}");
        }
    }

    #[tokio::test]
    async fn a_yes_to_a_directory_covers_the_files_in_it_for_the_call() {
        let asked = Arc::new(Mutex::new(0));
        let count = asked.clone();
        let yes: Asker = Arc::new(move |request: Request| {
            *count.lock().unwrap() += 1;
            request.allow();
        });
        let gate = Gate::new(Permit::default(), Some(yes));
        let root = Path::new("/work/repo");
        for (path, want, times) in [
            ("/dep/serde", Want::Search, 1),
            ("/dep/serde/src/lib.rs", Want::Read, 1),
            ("/dep/serde_json/lib.rs", Want::Read, 2),
        ] {
            assert_eq!(gate.pass(root, Path::new(path), want).await, Ok(()));
            assert_eq!(*asked.lock().unwrap(), times, "{path}");
        }
        let kept = gate
            .pass(root, Path::new("/dep/serde/.env"), Want::Read)
            .await;
        assert_eq!(kept, Err(Failure::Kept));
    }
}
