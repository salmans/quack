use std::cell::RefCell;

use kit::history;
use kit::tools::Tool;
use kit::types::Span;

use crate::bindings::exports::quack::skill::session::{Action, Effect, Guest, Manifest};
use crate::bindings::quack::batch::findings::{self, Check, Draft, Finding, Number};
use crate::bindings::quack::change::pulls::{self, Pull};
use crate::bindings::quack::feedback::reads::{self, Account, Observation};
use crate::bindings::quack::reading::toolbox as reading;
use crate::bindings::quack::skill::score::Score;
use crate::bindings::quack::skill::view::View;
use crate::bindings::quack::syntax::{definitions, toolbox as syntax};
use crate::bindings::quack::walk::walker::{self, Outline, Piece, Plan, Position, Whereabouts};
use crate::bindings::quack::web::toolbox as web;
use crate::bookmarks::Bookmarks;
use crate::change::Comparison;
use crate::inner::{
    Batch, Compared, Flagged, History, Looked, Picked, Pulls, Reads, Syntax, Toolbox, Walk,
};
use crate::look::Verdict;
use crate::refusal::Reader;
use crate::review::{self, Review};
use crate::stops::Stops;
use crate::tools;

// Reached only through `with_borrow*`, whose closures are sync, so no borrow outlives an await.
thread_local! {
    static STATE: RefCell<Review> = RefCell::new(Review::default());
    static COMPARISON: RefCell<Comparison> = RefCell::new(Comparison::default());
    static STOPS: RefCell<Stops> = RefCell::new(Stops::default());
    static BOOKMARKS: RefCell<Bookmarks> = RefCell::new(Bookmarks::default());
    static VERDICTS: RefCell<Vec<Verdict>> = const { RefCell::new(Vec::new()) };
}

struct Component;

crate::bindings::export!(Component with_types_in crate::bindings);

impl Guest for Component {
    fn describe() -> Manifest {
        review::manifest(&Imports)
    }

    async fn call(tool: String, args: String) -> Result<String, String> {
        let terms = STATE.with_borrow(Review::terms);
        let reply = tools::call(&Imports, terms, &tool, &args)
            .await
            .map_err(|refusal| refusal.explain(Reader::Agent))?;
        Ok(STATE.with_borrow_mut(|r| r.hear(&Imports, reply)))
    }

    async fn act(action: Action) -> Result<Vec<Effect>, String> {
        let found = review::go(&Imports, &action)
            .await
            .map_err(|refusal| refusal.explain(Reader::Owner))?;
        STATE.with_borrow_mut(|r| r.after(&Imports, action, found))
    }

    fn render() -> View {
        STATE.with_borrow(|r| r.view(&Imports))
    }
}

struct Imports;

impl Walk for Imports {
    async fn propose(&self, outline: Outline) -> Result<Plan, walker::Refusal> {
        walker::propose(outline).await
    }

    fn begin(&self) -> Result<(), walker::Refusal> {
        walker::begin()
    }

    fn show(&self, piece: Piece) -> Result<(), walker::Refusal> {
        walker::show(&piece)
    }

    fn skip(&self, span: Span, hint: Option<String>) -> Result<(), walker::Refusal> {
        walker::skip(&span, hint.as_deref())
    }

    async fn refer(
        &self,
        reference: walker::Reference,
        whereabouts: Whereabouts,
    ) -> Result<(), walker::Refusal> {
        walker::refer(reference, whereabouts).await
    }

    fn back(&self) -> Result<(), walker::Refusal> {
        walker::back()
    }

    fn surface(&self) -> Result<(), walker::Refusal> {
        walker::surface()
    }

    fn advance(&self) -> Result<(), walker::Refusal> {
        walker::advance()
    }

    fn delegate(&self, section: u32) -> Result<(), walker::Refusal> {
        walker::delegate(section)
    }

    fn delegate_part(&self, part: u32) -> Result<(), walker::Refusal> {
        walker::delegate_part(part)
    }

    fn plan(&self) -> Option<Plan> {
        walker::planned()
    }

    fn position(&self) -> Position {
        walker::where_we_are()
    }
}

impl Batch for Imports {
    fn add(&self, draft: Draft) -> Result<Number, findings::Refusal> {
        findings::add(&draft)
    }

    fn amend(&self, number: Number, draft: Draft) -> Result<(), findings::Refusal> {
        findings::amend(number, &draft)
    }

    fn settle(&self, number: Number, premise: u32, check: Check) -> Result<(), findings::Refusal> {
        findings::settle(number, premise, &check)
    }

    fn decide(&self, number: Number, question: u32, answer: &str) -> Result<(), findings::Refusal> {
        findings::decide(number, question, answer)
    }

    fn rate(&self, number: Number, score: Score) -> Result<(), findings::Refusal> {
        findings::rate(number, score)
    }

    fn adopt(&self, number: Number) -> Result<(), findings::Refusal> {
        findings::adopt(number)
    }

    fn set_aside(&self, number: Number, reason: &str) -> Result<(), findings::Refusal> {
        findings::set_aside(number, reason)
    }

    fn reopen(&self, number: Number) -> Result<(), findings::Refusal> {
        findings::reopen(number)
    }

    fn remove(&self, number: Number) -> Result<(), findings::Refusal> {
        findings::remove(number)
    }

    fn all(&self) -> Vec<Finding> {
        findings::all()
    }
}

impl Reads for Imports {
    fn shown(&self, piece: reads::Piece) {
        reads::shown(&piece);
    }

    fn give(
        &self,
        piece: reads::Piece,
        lines: u32,
        draft: reads::Draft,
    ) -> Result<reads::Read, reads::Refusal> {
        reads::give(&piece, lines, &draft)
    }

    fn confirm(&self, number: reads::Number) -> Result<(), reads::Refusal> {
        reads::confirm(number)
    }

    fn dismiss(&self, number: reads::Number, reason: Option<&str>) -> Result<(), reads::Refusal> {
        reads::dismiss(number, reason)
    }

    fn restore(&self, number: reads::Number) -> Result<(), reads::Refusal> {
        reads::restore(number)
    }

    fn awaiting(&self, number: reads::Number) -> Result<Observation, reads::Refusal> {
        reads::awaiting(number)
    }

    fn fulfil(&self, number: reads::Number, finding: Number) -> Result<(), reads::Refusal> {
        reads::fulfil(number, finding)
    }

    fn hear(&self, comments: Vec<reads::Comment>) -> Vec<Observation> {
        reads::hear(&comments)
    }

    fn heard(&self) -> Vec<Observation> {
        reads::heard()
    }

    fn accounts(&self) -> Vec<Account> {
        reads::accounts()
    }
}

impl Toolbox for Imports {
    fn tools(&self) -> Vec<Tool> {
        let mut tools = reading::tools();
        tools.extend(web::tools());
        tools.extend(syntax::tools());
        tools
    }

    async fn call(&self, name: &str, args: &str) -> Result<String, String> {
        let (name, args) = (name.to_owned(), args.to_owned());
        let has = |tools: Vec<Tool>| tools.iter().any(|tool| tool.name == name);
        if has(web::tools()) {
            web::call(name, args).await
        } else if has(syntax::tools()) {
            syntax::call(name, args).await
        } else {
            reading::call(name, args).await
        }
    }
}

impl Syntax for Imports {
    async fn among(&self, name: &str, paths: Vec<String>) -> Vec<Span> {
        definitions::among(name.to_owned(), paths).await
    }
}

impl History for Imports {
    async fn git(&self, args: Vec<String>) -> Result<String, history::Refusal> {
        history::git(args).await
    }
}

impl Compared for Imports {
    fn comparison<T>(&self, with: impl FnOnce(&mut Comparison) -> T) -> T {
        COMPARISON.with_borrow_mut(with)
    }
}

impl Picked for Imports {
    fn stops<T>(&self, with: impl FnOnce(&mut Stops) -> T) -> T {
        STOPS.with_borrow_mut(with)
    }
}

impl Flagged for Imports {
    fn bookmarks<T>(&self, with: impl FnOnce(&mut Bookmarks) -> T) -> T {
        BOOKMARKS.with_borrow_mut(with)
    }
}

impl Looked for Imports {
    fn verdicts<T>(&self, with: impl FnOnce(&mut Vec<Verdict>) -> T) -> T {
        VERDICTS.with_borrow_mut(with)
    }
}

impl Pulls for Imports {
    async fn open(&self, reference: String) -> Result<Pull, pulls::Refusal> {
        pulls::open(reference).await
    }

    fn opened(&self) -> Option<Pull> {
        pulls::opened()
    }
}
