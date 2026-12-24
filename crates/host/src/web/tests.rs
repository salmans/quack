//! Pages are fetched with a script in place of `curl`, which prints the answers prepared for it and
//! writes down how it was called. One ignored test opens a real page.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Mutex;

use tempfile::TempDir;

use super::*;
use crate::bindings::quack::workspace::web::Link;
use crate::permit::{Asker, Permit, Request, Wanted};

struct Site {
    dir: TempDir,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Site {
    /// A client that prints these answers, one at each call.
    fn new(answers: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for (n, answer) in answers.iter().enumerate() {
            std::fs::write(dir.path().join(format!("{n}")), answer).unwrap();
        }
        let here = dir.path().display();
        let script = format!(
            "#!/bin/sh\nn=$(ls {here} | grep -c '^call')\nprintf '%s\\n' \"$@\" > {here}/call$n\n\
             env > {here}/env\nexec /bin/cat {here}/$n\n"
        );
        let client = dir.path().join("client");
        std::fs::write(&client, script).unwrap();
        std::fs::set_permissions(&client, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            dir,
            asked: Arc::default(),
        }
    }

    fn client(&self) -> PathBuf {
        self.dir.path().join("client")
    }

    fn call(&self, n: usize) -> Option<String> {
        std::fs::read_to_string(self.dir.path().join(format!("call{n}"))).ok()
    }

    /// Fetches with each page asked about answered by `yes`, and every site at `ip`.
    async fn fetch(&self, address: &str, ip: &str, yes: fn(&str) -> bool) -> Result<Page, Refusal> {
        let asked = self.asked.clone();
        let asker: Asker = Arc::new(move |request: Request| {
            let Wanted::Page(address) = &request.wanted else {
                panic!("{request:?} is not for a page");
            };
            let agreed = yes(address);
            asked.lock().unwrap().push(address.clone());
            match agreed {
                true => request.allow(),
                false => request.refuse(),
            }
        });
        let gate = Gate::new(Permit::default(), Some(asker));
        let resolve = async |_: &str| Ok(vec![ip.parse().unwrap()]);
        fetch(self.client().as_ref(), resolve, &gate, address).await
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

const PAGE: &str = "HTTP/2 200\r\ncontent-type: text/html; charset=utf-8\r\n\r\n<p>Hello.</p>";
const PUBLIC: &str = "93.184.215.14";

#[tokio::test]
async fn a_page_is_asked_about_and_fetched_from_the_address_that_was_checked() {
    let site = Site::new(&[PAGE]);
    let page = site
        .fetch("https://Example.com/a b#c", PUBLIC, |_| true)
        .await;
    let page = page.unwrap();
    assert_eq!(page.address, "https://example.com/a%20b");
    assert_eq!(
        (&*page.kind, &*page.text, page.cut),
        ("text/html", "<p>Hello.</p>", false)
    );
    assert_eq!(site.asked(), ["https://example.com/a%20b"]);
    let call = site.call(0).unwrap();
    assert!(call.starts_with("--disable\n"), "{call}");
    assert!(call.contains("\nexample.com:443:93.184.215.14\n"), "{call}");
    assert!(!call.contains("--location"), "{call}");
    // Nothing of the owner's environment goes to the client.
    let env = std::fs::read_to_string(site.dir.path().join("env")).unwrap();
    assert!(!env.contains("HOME=") && !env.contains("CARGO"), "{env}");
}

#[tokio::test]
async fn nothing_is_looked_up_or_sent_when_the_owner_says_no() {
    let site = Site::new(&[PAGE]);
    let permit = Permit::default();
    let gate = Gate::new(permit, Some(Arc::new(|request: Request| request.refuse())));
    let resolve = async |_: &str| panic!("the name was looked up");
    let refused = fetch(
        site.client().as_ref(),
        resolve,
        &gate,
        "https://example.com/",
    )
    .await;
    assert_eq!(refused, Err(Refusal::Refused));
    assert_eq!(site.call(0), None);
}

#[tokio::test]
async fn a_move_within_the_site_is_followed_and_one_to_another_is_asked_about() {
    let within = "HTTP/1.1 302 Found\r\nLocation: /b\r\n\r\n";
    let away = "HTTP/1.1 301 Moved\r\nlocation: https://other.org/c\r\n\r\n";
    let site = Site::new(&[within, away, PAGE]);
    let page = site.fetch("https://example.com/a", PUBLIC, |_| true).await;
    assert_eq!(page.unwrap().address, "https://other.org/c");
    assert_eq!(
        site.asked(),
        ["https://example.com/a", "https://other.org/c"]
    );

    let site = Site::new(&[away, PAGE]);
    let page = site
        .fetch("https://example.com/a", PUBLIC, |a| !a.contains("other"))
        .await;
    assert_eq!(page, Err(Refusal::Refused));
    assert_eq!(site.call(1), None);

    for location in [
        "http://example.com/",
        "https://127.0.0.1/",
        "file:///etc/passwd",
    ] {
        let site = Site::new(&[&format!("HTTP/2 302\r\nlocation: {location}\r\n\r\n"), PAGE]);
        let page = site.fetch("https://example.com/a", PUBLIC, |_| true).await;
        assert!(matches!(page, Err(Refusal::NotAllowed(_))), "{page:?}");
        assert_eq!(site.call(1), None, "{location}");
    }

    let site = Site::new(&[within; 9]);
    let page = site.fetch("https://example.com/a", PUBLIC, |_| true).await;
    assert!(matches!(page, Err(Refusal::Failed(why)) if why.contains("more than 5 times")));
}

#[tokio::test]
async fn a_site_on_the_owners_own_network_is_not_reached() {
    for ip in [
        "127.0.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "::1",
        "fd00::1",
    ] {
        let site = Site::new(&[PAGE]);
        let refused = site.fetch("https://example.com/", ip, |_| true).await;
        assert!(matches!(refused, Err(Refusal::NotAllowed(why)) if why.contains("own machine")));
        assert_eq!(site.call(0), None, "{ip}");
    }
}

#[tokio::test]
async fn an_answer_that_is_no_page_says_what_it_is() {
    let image = "HTTP/2 200\r\ncontent-type: image/png\r\n\r\nx";
    let missing = "HTTP/2 404\r\ncontent-type: text/html\r\n\r\nNo.";
    for (answer, refusal) in [
        (image, Refusal::NotText("image/png".into())),
        (missing, Refusal::Status(404)),
        (
            "nonsense",
            Refusal::Failed("The site's answer makes no sense.".into()),
        ),
    ] {
        let site = Site::new(&[answer]);
        let got = site.fetch("https://example.com/", PUBLIC, |_| true).await;
        assert_eq!(got, Err(refusal));
    }
    let long = format!("{PAGE}{}", "x".repeat(3 * 1024 * 1024));
    let site = Site::new(&[&long]);
    let page = site.fetch("https://example.com/", PUBLIC, |_| true).await;
    let page = page.unwrap();
    assert!(page.cut && (page.text.len() as u64) < ANSWER);
}

#[test]
fn an_address_that_is_not_a_public_sites_page_is_refused_with_the_reason() {
    for (address, why) in [
        ("example.com/a", "not a whole address"),
        ("http://example.com/", "https://"),
        ("file:///etc/passwd", "https://"),
        ("https://me:secret@example.com/", "sign-in"),
        ("https://example.com:8443/", "port"),
        ("https://10.0.0.1/", "by number"),
        ("https://2130706433/", "by number"),
        ("https://[::1]/", "by number"),
        ("https://localhost/", "public web"),
        ("https://printer.local/", "public web"),
        ("https://example.com./", "public web"),
        (
            &format!("https://example.com/{}", "a".repeat(500)),
            "longer than 500",
        ),
    ] {
        let refused = Address::parse(address).unwrap_err();
        assert!(refused.contains(why), "{address}: {refused}");
    }
    // A name in another script shows as what it is, not as what it looks like.
    let disguised = Address::parse("https://ex\u{430}mple.com/").unwrap();
    assert!(disguised.to_string().starts_with("https://xn--"));
}

#[test]
fn only_addresses_of_the_public_internet_are_public() {
    for own in [
        "0.0.0.0",
        "10.1.2.3",
        "100.64.0.1",
        "172.16.0.1",
        "192.0.0.1",
        "198.18.0.1",
        "224.0.0.1",
        "255.255.255.255",
        "::",
        "::ffff:127.0.0.1",
        "::ffff:8.8.8.8",
        "fe80::1",
        "ff02::1",
        "2001:db8::1",
        "2002:7f00:1::",
        "64:ff9b::a00:1",
    ] {
        assert!(!public(own.parse().unwrap()), "{own}");
    }
    for ip in [
        "8.8.8.8",
        "100.63.0.1",
        "172.32.0.1",
        "2606:4700::1111",
        "64:ff9b::808:808",
    ] {
        assert!(public(ip.parse().unwrap()), "{ip}");
    }
}

#[tokio::test]
async fn a_search_is_sent_as_the_owner_saw_it() {
    let dir = tempfile::tempdir().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (shown, sent) = (seen.clone(), seen.clone());
    let asker: Asker = Arc::new(move |request: Request| {
        shown.lock().unwrap().push(format!("{:?}", request.wanted));
        request.allow();
    });
    let found = Found {
        links: vec![Link {
            title: "serde".into(),
            address: "https://serde.rs".into(),
        }],
        summary: "A crate.".into(),
    };
    let answer = found.clone();
    let finder: Finder = Arc::new(move |query| {
        sent.lock().unwrap().push(query);
        let answer = answer.clone();
        Box::pin(async move { Ok(answer) })
    });
    let workspace = Workspace::open(dir.path()).unwrap();
    let workspace = workspace.through(Gate::new(Permit::default(), Some(asker)));
    let search = Search {
        query: "  serde\n   derive ".into(),
    };
    let nowhere = search.answer(&workspace).await;
    assert!(matches!(nowhere, Err(Refusal::Failed(_))));
    let workspace = workspace.finding(finder);
    assert_eq!(search.answer(&workspace).await, Ok(found));
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen, ["Search(\"serde derive\")", "serde derive"]);
}

#[test]
fn a_query_the_owner_could_not_read_whole_is_refused() {
    for query in [
        " \n",
        "a\u{200b}b",
        "a\u{202e}b",
        "a\u{e0041}b",
        "a\u{7}b",
        &"a ".repeat(151),
    ] {
        assert!(plain(query).is_err(), "{query:?}");
    }
    assert_eq!(plain("größe  \"x\" 型"), Ok("größe \"x\" 型".into()));
}

#[tokio::test]
#[ignore = "opens a page of the real web"]
async fn a_real_page_is_fetched_by_curl() {
    let gate = Gate::new(
        Permit::default(),
        Some(Arc::new(|request: Request| request.allow())),
    );
    let resolve = async |host: &str| {
        let found = tokio::net::lookup_host((host, 443)).await?;
        Ok(found.map(|at| at.ip()).collect())
    };
    let page = fetch("curl".as_ref(), resolve, &gate, "https://docs.rs/serde").await;
    let page = page.unwrap();
    assert!(
        page.address.starts_with("https://docs.rs/serde/"),
        "{}",
        page.address
    );
    assert!(page.text.contains("Serde"));
}
