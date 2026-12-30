//! The Neovim follower against a real Neovim: each test starts `nvim --clean --headless` of its
//! own, listening on a socket in a temporary directory, and stops it at the end. Without `nvim`
//! on PATH the tests say so and pass.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use host::{Delta, Hunk, Span};
use serde_json::{Value, json};
use tempfile::TempDir;
use tui::Old;

use super::{
    Address, Choice, Follower, Found, Haunts, Marks, Neovim, Order, Paint, Piece, Pointed, Report,
    Selected, Trouble, Want,
};
use crate::highlight::Highlight;
use crate::settings::{Setting, Source};

/// A Neovim of the test's own, and a workspace beside it.
struct Instance {
    socket: PathBuf,
    root: PathBuf,
    child: Child,
    _dir: TempDir,
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _stopped = self.child.kill();
        let _reaped = self.child.wait();
    }
}

fn installed() -> bool {
    let found = Command::new("nvim").arg("--version").output().is_ok();
    if !found {
        eprintln!("nvim is not on PATH, so this test of the Neovim follower is skipped.");
    }
    found
}

impl Instance {
    /// A Neovim with no interface attached, or `None` when Neovim is not installed.
    fn start() -> Option<Instance> {
        installed().then(|| {
            Self::run(|socket| {
                let mut nvim = Command::new("nvim");
                nvim.args(["--clean", "--headless", "--listen"]).arg(socket);
                nvim
            })
        })
    }

    /// A Neovim someone looks at: it draws on a pseudo-terminal that a Python script holds.
    /// `None` without Neovim or Python.
    fn seen() -> Option<Instance> {
        if !installed() {
            return None;
        }
        if Command::new("python3").arg("--version").output().is_err() {
            eprintln!("python3 is not on PATH, so no terminal is made for this test.");
            return None;
        }
        Some(Self::run(|socket| {
            let mut python = Command::new("python3");
            python.args(["-I", "-c", HOLD]).arg(socket);
            python
        }))
    }

    fn run(command: impl Fn(&PathBuf) -> Command) -> Instance {
        let dir = tempfile::tempdir().unwrap();
        // The name Neovim gives the socket it opens for itself.
        let socket = dir.path().join("nvim.1.0");
        let root = dir.path().join("ws");
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let child = command(&socket)
            // A test run from a terminal inside Neovim must not talk to that Neovim.
            .env_remove("NVIM")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let instance = Instance {
            socket,
            root,
            child,
            _dir: dir,
        };
        let started = Instant::now();
        while instance.ask("1").is_none() {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "Neovim did not start"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        instance
    }

    fn address(&self) -> String {
        self.socket.display().to_string()
    }

    fn neovim(&self, highlight: Highlight) -> Neovim {
        Neovim {
            address: Address::Named(self.address()),
            highlight,
        }
    }

    fn follower(&self) -> Follower {
        Follower::Neovim(self.neovim(Highlight::Derived))
    }

    /// What the probe makes of the highlight spelled `spelled`.
    async fn probe(&self, spelled: &str) -> Paint {
        let highlight = match spelled {
            "" => Highlight::Derived,
            spelled => Highlight::parse(spelled).unwrap(),
        };
        self.neovim(highlight).probe().await.unwrap()
    }

    /// What Neovim prints for the Vim expression, or `None` when it does not answer.
    fn ask(&self, expression: &str) -> Option<String> {
        let output = Command::new("nvim")
            .arg("--server")
            .arg(&self.socket)
            .args(["--remote-expr", expression])
            .output()
            .unwrap();
        let printed = String::from_utf8(output.stdout).unwrap();
        output.status.success().then(|| printed.trim().to_owned())
    }

    /// What the Lua chunk returns, as JSON.
    fn lua(&self, chunk: &str) -> Value {
        let quoted = chunk.replace('\'', "''");
        let expression =
            format!("luaeval('vim.json.encode(assert(loadstring(_A))())', '{quoted}')");
        let printed = self.ask(&expression).unwrap_or_else(|| panic!("{chunk}"));
        serde_json::from_str(&printed).unwrap_or_else(|_| panic!("{chunk}: {printed}"))
    }

    /// Runs the Lua chunk for what it does.
    fn run_lua(&self, chunk: &str) {
        self.lua(&format!("{chunk}\nreturn true"));
    }

    /// A file of `lines` numbered lines in the workspace.
    fn file(&self, name: &str, lines: u32) -> PathBuf {
        let path = self.root.join(name);
        let text: String = (1..=lines).map(|n| format!("line {n}\n")).collect();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn piece(&self, name: &str, first: u32, last: u32, title: &str) -> Piece {
        Piece {
            root: self.root.clone(),
            span: Span {
                path: name.into(),
                first,
                last,
            },
            title: title.into(),
        }
    }

    /// The current window's file, its cursor's line, and its first line.
    fn window(&self) -> Value {
        self.lua(
            "local w = vim.api.nvim_get_current_win()
             return { vim.api.nvim_buf_get_name(vim.api.nvim_win_get_buf(w)),
                      vim.api.nvim_win_get_cursor(w)[1], vim.fn.line('w0', w) }",
        )
    }

    /// Every line highlighted as the piece, in every buffer, as "file:line".
    fn pieces(&self) -> Vec<String> {
        let found = self.lua(
            "local ns = vim.api.nvim_create_namespace('quack-piece')
             local found = {}
             for _, buf in ipairs(vim.api.nvim_list_bufs()) do
               local marks = vim.api.nvim_buf_get_extmarks(buf, ns, 0, -1, { details = true })
               for _, mark in ipairs(marks) do
                 assert(mark[4].line_hl_group == 'QuackPiece')
                 local name = vim.fn.fnamemodify(vim.api.nvim_buf_get_name(buf), ':t')
                 found[#found + 1] = name .. ':' .. (mark[2] + 1)
               end
             end
             return found",
        );
        let lines = found.as_array().cloned().unwrap_or_default();
        lines
            .iter()
            .map(|line| line.as_str().unwrap().to_owned())
            .collect()
    }

    /// The marks of the change in the buffer of `name`, first to last: each one's line, its sign,
    /// its highlight, and the removed lines drawn at it, after `^` when they are above it.
    fn marks(&self, name: &str) -> String {
        let file = self.root.join(name);
        let found = self.lua(&format!(
            "local ns = vim.api.nvim_create_namespace('quack-change')
             local buf = vim.fn.bufnr({})
             local found = {{}}
             local marks = vim.api.nvim_buf_get_extmarks(buf, ns, 0, -1, {{ details = true }})
             for _, mark in ipairs(marks) do
               local d = mark[4]
               local old = {{}}
               for _, line in ipairs(d.virt_lines or {{}}) do
                 assert(line[1][2] == 'QuackRemoved')
                 old[#old + 1] = line[1][1]
               end
               local drawn = #old > 0 and ((d.virt_lines_above and ' ^' or ' v') .. table.concat(old, '/')) or ''
               found[#found + 1] = (mark[2] + 1) .. ' ' .. vim.trim(d.sign_text or '.') .. ' '
                 .. (d.line_hl_group or 'nil') .. drawn
             end
             return table.concat(found, ' | ')",
            json!(file.to_str().unwrap())
        ));
        found.as_str().unwrap().to_owned()
    }

    fn modified(&self, name: &str) -> Value {
        let file = self.root.join(name);
        self.lua(&format!(
            "return vim.bo[vim.fn.bufnr({})].modified",
            json!(file.to_str().unwrap())
        ))
    }

    /// The definition of `QuackPiece` as Neovim has it.
    fn painted(&self) -> Value {
        self.lua("return vim.api.nvim_get_hl(0, { name = 'QuackPiece' })")
    }
}

/// Holds a pseudo-terminal running Neovim, which listens at the address given, and reads what
/// it draws.
const HOLD: &str = "import os, pty, select, sys, time
pid, fd = pty.fork()
if pid == 0:
    env = dict(os.environ, TERM='xterm-256color')
    os.execvpe('nvim', ['nvim', '--clean', '--listen', sys.argv[1]], env)
end = time.time() + 60
while time.time() < end:
    if select.select([fd], [], [], 0.2)[0]:
        try:
            os.read(fd, 65536)
        except OSError:
            break
";

/// No change to mark.
fn plain() -> Marks {
    Marks {
        delta: Delta::Unchanged,
        old: Old::Brief,
    }
}

async fn carry(instance: &Instance, order: Order) -> Report {
    instance.follower().carry(&order).await.unwrap()
}

fn done(report: &Report) -> bool {
    matches!(report, Report::Done)
}

#[tokio::test]
async fn a_piece_is_shown_in_the_current_window_with_its_lines_highlighted() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    let file = nvim.file("a.rs", 100);
    let before = std::fs::read(&file).unwrap();
    let show = || Order::Show(nvim.piece("a.rs", 40, 45, "the piece"), plain());
    assert!(done(&carry(&nvim, show()).await));
    let window = nvim.window();
    assert_eq!(window[0], json!(file.to_str().unwrap()));
    assert_eq!(window[1], json!(40));
    // The piece starts in the window's top third, with lines of the file above it.
    let top = window[2].as_u64().unwrap();
    assert!((30..40).contains(&top), "{window}");
    let lines: Vec<String> = (40..=45).map(|line| format!("a.rs:{line}")).collect();
    assert_eq!(nvim.pieces(), lines);
    assert_eq!(
        nvim.lua("return vim.g.quack_piece"),
        json!({ "file": file.to_str().unwrap(), "first": 40, "last": 45, "title": "the piece" })
    );
    assert_eq!(nvim.lua("return vim.bo.filetype"), json!("rust"));
    assert_eq!(nvim.modified("a.rs"), json!(false));
    assert_eq!(std::fs::read(&file).unwrap(), before);

    // The same piece again changes nothing.
    assert!(done(&carry(&nvim, show()).await));
    assert_eq!(nvim.pieces(), lines);
}

#[tokio::test]
async fn a_piece_in_another_file_moves_the_highlight_and_clearing_removes_it() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    let first = nvim.file("a.rs", 50);
    let second = nvim.file("b.rs", 50);
    let bytes = (
        std::fs::read(&first).unwrap(),
        std::fs::read(&second).unwrap(),
    );
    let one = Order::Show(nvim.piece("a.rs", 3, 4, "one"), plain());
    assert!(done(&carry(&nvim, one).await));
    let two = Order::Show(nvim.piece("b.rs", 1, 2, "two"), plain());
    assert!(done(&carry(&nvim, two).await));
    assert_eq!(nvim.pieces(), ["b.rs:1", "b.rs:2"]);
    assert_eq!(nvim.window()[0], json!(second.to_str().unwrap()));
    assert!(done(&carry(&nvim, Order::Clear).await));
    assert!(nvim.pieces().is_empty());
    assert_eq!(nvim.lua("return vim.g.quack_piece"), Value::Null);
    assert!(done(&carry(&nvim, Order::Clear).await));
    assert_eq!(nvim.modified("a.rs"), json!(false));
    assert_eq!(nvim.modified("b.rs"), json!(false));
    assert_eq!(
        (
            std::fs::read(&first).unwrap(),
            std::fs::read(&second).unwrap()
        ),
        bytes
    );
}

#[tokio::test]
async fn a_piece_past_the_end_of_its_file_is_shown_as_far_as_the_file_goes() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    nvim.file("a.rs", 3);
    let show = Order::Show(nvim.piece("a.rs", 2, 9, "long"), plain());
    assert!(done(&carry(&nvim, show).await));
    assert_eq!(nvim.pieces(), ["a.rs:2", "a.rs:3"]);
    let beyond = Order::Show(nvim.piece("a.rs", 7, 9, "gone"), plain());
    assert!(done(&carry(&nvim, beyond).await));
    assert!(nvim.pieces().is_empty());
    assert_eq!(nvim.window()[1], json!(3));
}

#[tokio::test]
async fn a_buffer_the_owner_changed_is_kept_as_it_is_and_still_goes_to_the_lines() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    let file = nvim.file("a.rs", 60);
    let before = std::fs::read(&file).unwrap();
    nvim.run_lua(&format!(
        "vim.cmd.edit({})
         vim.api.nvim_buf_set_lines(0, 0, 0, false, {{ 'mine' }})",
        json!(file.to_str().unwrap())
    ));
    let show = Order::Show(nvim.piece("a.rs", 30, 31, "t"), plain());
    assert!(done(&carry(&nvim, show).await));
    assert_eq!(nvim.modified("a.rs"), json!(true));
    assert_eq!(nvim.lua("return vim.fn.getline(1)"), json!("mine"));
    assert_eq!(nvim.window()[1], json!(30));
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[tokio::test]
async fn hostile_file_names_and_titles_arrive_whole() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    let name = "it's \"a\" [[b]] $(c) %d \\ é.rs";
    let file = nvim.file(name, 5);
    let title = "'); os.exit() --[[ \"quoted\"\n]] é 😀 \\n";
    let show = Order::Show(nvim.piece(name, 2, 3, title), plain());
    assert!(done(&carry(&nvim, show).await));
    assert_eq!(nvim.window()[0], json!(file.to_str().unwrap()));
    assert_eq!(nvim.lua("return vim.g.quack_piece.title"), json!(title));
    let selected = carry(&nvim, Order::Select(Want::Attach)).await;
    assert!(
        matches!(&selected, Report::Selected(Want::Attach, Selected::Lines { file: said, first: 2, last: 2 }) if *said == file),
        "{selected:?}"
    );
}

#[tokio::test]
async fn the_selection_is_the_lines_selected_or_the_cursors_line() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    let nothing = carry(&nvim, Order::Select(Want::Attach)).await;
    assert!(matches!(
        nothing,
        Report::Selected(Want::Attach, Selected::Nothing)
    ));
    let file = nvim.file("a.rs", 30);
    let visit = Order::Visit(nvim.piece("a.rs", 7, 7, ""));
    assert!(done(&carry(&nvim, visit).await));
    let lines = |report: Report| match report {
        Report::Selected(Want::Bookmark, Selected::Lines { file, first, last }) => {
            (file, first, last)
        }
        other => panic!("{other:?}"),
    };
    let line = lines(carry(&nvim, Order::Select(Want::Bookmark)).await);
    assert_eq!(line, (file.clone(), 7, 7));
    // Lines selected upwards, as Neovim has them while they are being selected.
    nvim.ask("nvim_input('Vkk')").unwrap();
    assert_eq!(nvim.lua("return vim.fn.mode()"), json!("V"));
    let region = lines(carry(&nvim, Order::Select(Want::Bookmark)).await);
    assert_eq!(region, (file, 5, 7));
}

#[tokio::test]
async fn a_missing_file_is_refused_and_visiting_goes_to_the_line() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    let missing = Order::Show(nvim.piece("nope.rs", 1, 2, "t"), plain());
    let fault = nvim.follower().carry(&missing).await.unwrap_err();
    assert_eq!(fault.trouble, Trouble::Refused);
    assert!(
        fault.to_string().ends_with("nope.rs cannot be read."),
        "{fault}"
    );
    let file = nvim.file("a.rs", 30);
    let visit = Order::Visit(nvim.piece("a.rs", 12, 14, "t"));
    assert!(done(&carry(&nvim, visit).await));
    assert_eq!(nvim.window(), json!([file.to_str().unwrap(), 12, 1]));
    assert!(nvim.pieces().is_empty());
}

#[tokio::test]
async fn the_probe_answers_and_an_address_no_one_listens_at_fails_fast() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    assert_eq!(nvim.probe("").await, Paint::Set);
    let nowhere = Neovim {
        address: Address::Named(nvim.root.join("nothing").display().to_string()),
        highlight: Highlight::Derived,
    };
    let started = Instant::now();
    let fault = nowhere.probe().await.unwrap_err();
    assert_eq!(fault.trouble, Trouble::Refused);
    assert!(started.elapsed() < Duration::from_secs(2));
    let setting = Setting {
        value: Highlight::Derived,
        source: Source::Default,
    };
    let chosen = Choice::Neovim(Address::Named(
        nvim.root.join("nothing").display().to_string(),
    ));
    let found = super::reach(Some(chosen), &setting).await;
    let Found::Down(follower, _) = found else {
        panic!("a chosen Neovim that does not answer is down");
    };
    assert_eq!(follower.name(), "Neovim");
    let found = Found::Down(follower, fault).spawn(|_| {});
    let sentence = found.sentence().unwrap();
    assert!(
        sentence.starts_with("Neovim did not answer (") && sentence.contains(":echo v:servername"),
        "{sentence}"
    );
}

#[tokio::test]
async fn asking_again_and_again_leaves_nothing_behind() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    nvim.file("a.rs", 10);
    for _ in 0..3 {
        let show = Order::Show(nvim.piece("a.rs", 2, 3, "t"), plain());
        assert!(done(&carry(&nvim, show).await));
    }
    assert_eq!(nvim.pieces(), ["a.rs:2", "a.rs:3"]);
    let globals = nvim.lua(
        "local named = {}
         for name in pairs(_G) do
           if tostring(name):lower():find('quack') then named[#named + 1] = name end
         end
         return #named",
    );
    assert_eq!(globals, json!(0));
    assert_eq!(nvim.lua("return #vim.api.nvim_list_bufs()"), json!(2));
}

#[tokio::test]
async fn the_derived_highlight_is_quiet_or_lies_between_the_themes_colours() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    // A theme that leaves the background to the terminal has no colour to shade.
    nvim.run_lua("vim.api.nvim_set_hl(0, 'Normal', {})");
    assert_eq!(nvim.probe("").await, Paint::Set);
    assert_eq!(nvim.painted(), json!({ "link": "CursorLine" }));
    nvim.run_lua(
        "vim.o.termguicolors = true
         vim.api.nvim_set_hl(0, 'Normal', { bg = '#000000', fg = '#ffffff' })",
    );
    assert_eq!(nvim.probe("").await, Paint::Set);
    // 15 parts in 100 of the way from black to white.
    assert_eq!(nvim.painted(), json!({ "bg": 0x26_26_26 }));
    // A theme set after it changes the shade with the next question.
    nvim.run_lua("vim.api.nvim_set_hl(0, 'Normal', { bg = '#ffffff', fg = '#000000' })");
    assert_eq!(nvim.probe("").await, Paint::Set);
    assert_eq!(nvim.painted(), json!({ "bg": 0xd9_d9_d9 }));
}

#[tokio::test]
async fn a_colour_or_a_group_setting_defines_the_highlight_and_a_new_setting_replaces_it() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    assert_eq!(nvim.probe("#2a3340").await, Paint::Set);
    // Where the terminal shows 256 colours, the nearest of them.
    let near = crate::highlight::indexed(0x2a, 0x33, 0x40);
    assert_eq!(nvim.painted(), json!({ "bg": 0x2a_33_40, "ctermbg": near }));
    assert_eq!(nvim.probe("red").await, Paint::Set);
    assert_eq!(nvim.painted(), json!({ "bg": 0xff_00_00 }));
    assert_eq!(nvim.probe("face:Visual").await, Paint::Set);
    assert_eq!(nvim.painted(), json!({ "link": "Visual" }));
}

#[tokio::test]
async fn the_owners_own_highlight_is_kept_until_a_theme_clears_it() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    nvim.run_lua("vim.api.nvim_set_hl(0, 'QuackPiece', { bg = '#102030' })");
    assert_eq!(nvim.probe("#2a3340").await, Paint::Owners);
    assert_eq!(nvim.painted(), json!({ "bg": 0x10_20_30 }));
    // One the owner sets after quack defined its own is theirs as well.
    nvim.run_lua("vim.cmd('highlight clear')");
    assert_eq!(nvim.probe("#2a3340").await, Paint::Set);
    nvim.run_lua("vim.api.nvim_set_hl(0, 'QuackPiece', { link = 'Search' })");
    assert_eq!(nvim.probe("#2a3340").await, Paint::Owners);
    assert_eq!(nvim.painted(), json!({ "link": "Search" }));
    let setting = Setting {
        value: Highlight::parse("#2a3340").unwrap(),
        source: Source::File,
    };
    let chosen = Choice::Neovim(Address::Named(nvim.address()));
    let Found::Live(_, Some(note)) = super::reach(Some(chosen), &setting).await else {
        panic!("no note of the owner's highlight");
    };
    assert_eq!(
        note,
        "Your own QuackPiece highlight in Neovim is kept, so the highlight the config file \
         gives is not used there."
    );
}

#[tokio::test]
async fn an_unknown_colour_is_reported_and_the_highlight_derived_meanwhile() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    assert_eq!(nvim.probe("notacolour").await, Paint::Unknown);
    assert_eq!(nvim.painted(), json!({ "link": "CursorLine" }));
    let setting = Setting {
        value: Highlight::parse("notacolour").unwrap(),
        source: Source::File,
    };
    let chosen = Choice::Neovim(Address::Named(nvim.address()));
    let Found::Live(_, Some(note)) = super::reach(Some(chosen), &setting).await else {
        panic!("no note of the colour");
    };
    assert_eq!(
        note,
        "Neovim does not know the colour \"notacolour\" that the config file gives for the \
         highlight, so the piece is shaded from your Neovim theme instead."
    );
}

fn hunk(first: u32, added: u32, removed: &[&str]) -> Hunk {
    Hunk {
        first,
        added,
        removed: removed.iter().map(|line| (*line).into()).collect(),
    }
}

#[tokio::test]
async fn a_change_is_marked_under_the_piece_and_clearing_removes_the_marks() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    let path = nvim.file("a.rs", 20);
    let text = std::fs::read_to_string(&path).unwrap();
    let edited = |old| Marks {
        delta: Delta::Edited(vec![
            hunk(2, 2, &[]),
            hunk(5, 1, &["old\té"]),
            hunk(9, 0, &["far"]),
            hunk(21, 0, &["end"]),
        ]),
        old,
    };
    let piece = nvim.piece("a.rs", 4, 6, "the piece");
    let shown = Order::Show(piece.clone(), edited(Old::Brief));
    assert!(done(&carry(&nvim, shown).await));
    // Away from the piece the removed lines are not drawn: a sign says where they stood.
    assert_eq!(
        nvim.marks("a.rs"),
        "2 + QuackAdded | 3 + QuackAdded | 5 ~ QuackModified ^- old        é | 9 ‾ nil | 20 _ nil"
    );
    assert_eq!(nvim.pieces(), ["a.rs:4", "a.rs:5", "a.rs:6"]);
    let whole = Order::Mark(piece, edited(Old::Whole));
    assert!(done(&carry(&nvim, whole).await));
    assert_eq!(
        nvim.marks("a.rs"),
        "2 + QuackAdded | 3 + QuackAdded | 5 ~ QuackModified ^- old        é | 9 . nil ^- far | \
         20 . nil v- end"
    );
    // Marking again leaves the piece where it is.
    assert_eq!(nvim.pieces(), ["a.rs:4", "a.rs:5", "a.rs:6"]);
    assert!(done(&carry(&nvim, Order::Clear).await));
    assert_eq!(nvim.marks("a.rs"), "");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    assert_eq!(nvim.modified("a.rs"), json!(false));
}

#[tokio::test]
async fn a_new_file_is_marked_to_its_end_and_the_next_piece_takes_the_marks_away() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    nvim.file("a.rs", 3);
    nvim.file("b.rs", 3);
    let made = Marks {
        delta: Delta::Created,
        old: Old::Brief,
    };
    let first = Order::Show(nvim.piece("a.rs", 1, 2, "new"), made);
    assert!(done(&carry(&nvim, first).await));
    assert_eq!(nvim.marks("a.rs"), "1 + nil | 2 + nil | 3 + nil");
    let next = Order::Show(nvim.piece("b.rs", 1, 2, "as it was"), plain());
    assert!(done(&carry(&nvim, next).await));
    assert_eq!(nvim.marks("a.rs"), "");
}

#[tokio::test]
async fn more_removed_lines_than_one_question_carries_are_shown_in_brief() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    nvim.file("a.rs", 5);
    let marks = |removed| Marks {
        delta: Delta::Edited(vec![Hunk {
            first: 2,
            added: 1,
            removed,
        }]),
        old: Old::Whole,
    };
    for removed in [vec!["x".repeat(100); 9000], vec!["x".repeat(900_000)]] {
        let show = Order::Show(nvim.piece("a.rs", 1, 3, "long"), marks(removed));
        assert!(done(&carry(&nvim, show).await));
        assert!(nvim.marks("a.rs").starts_with("2 ~ QuackModified"));
    }
}

#[tokio::test]
async fn the_name_under_the_cursor_is_said_with_its_line_and_none_off_a_word() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    let path = nvim.root.join("a.rs");
    std::fs::write(&path, "fn main() {\n\n    let total = apply_all(3);\n}\n").unwrap();
    let visit = Order::Visit(nvim.piece("a.rs", 3, 3, ""));
    assert!(done(&carry(&nvim, visit).await));
    nvim.run_lua("vim.api.nvim_win_set_cursor(0, { 3, 18 })");
    let pointed = carry(&nvim, Order::Point).await;
    assert!(
        matches!(&pointed, Report::Pointed(Pointed::Name { name, file, line: 3 }) if name == "apply_all" && *file == path),
        "{pointed:?}"
    );
    nvim.run_lua("vim.api.nvim_win_set_cursor(0, { 2, 0 })");
    let nothing = carry(&nvim, Order::Point).await;
    assert!(matches!(nothing, Report::Pointed(Pointed::Nothing)));
}

#[tokio::test]
async fn from_a_terminal_inside_neovim_the_code_is_shown_beside_it() {
    let Some(nvim) = Instance::start() else {
        return;
    };
    let file = nvim.file("a.rs", 30);
    // quack runs in a terminal that fills Neovim: the only window, and the current one.
    nvim.run_lua("vim.cmd.terminal('cat')");
    let terminal = nvim.lua("return vim.api.nvim_get_current_win()");
    let show = Order::Show(nvim.piece("a.rs", 10, 12, "t"), plain());
    assert!(done(&carry(&nvim, show).await));
    assert_eq!(nvim.lua("return vim.api.nvim_get_current_win()"), terminal);
    assert_eq!(nvim.lua("return vim.bo.buftype"), json!("terminal"));
    let beside = nvim.lua(
        "local shown = {}
         for _, w in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
           local name = vim.api.nvim_buf_get_name(vim.api.nvim_win_get_buf(w))
           shown[#shown + 1] = { vim.fn.fnamemodify(name, ':t'), vim.api.nvim_win_get_cursor(w)[1] }
         end
         return shown",
    );
    assert_eq!(beside.as_array().map(Vec::len), Some(2), "{beside}");
    assert_eq!(beside[0], json!(["a.rs", 10]));

    // The next piece goes to the same window, and no third one is made.
    let next = Order::Show(nvim.piece("a.rs", 20, 21, "t"), plain());
    assert!(done(&carry(&nvim, next).await));
    assert_eq!(
        nvim.lua("return #vim.api.nvim_tabpage_list_wins(0)"),
        json!(2)
    );

    // The owner selects lines there and comes back to the terminal to ask for them.
    nvim.run_lua(
        "vim.cmd.wincmd('h')
         vim.cmd('normal! 4GVjj')
         vim.cmd('normal! \\27')
         vim.cmd.wincmd('l')",
    );
    assert_eq!(nvim.lua("return vim.bo.buftype"), json!("terminal"));
    let selected = carry(&nvim, Order::Select(Want::Attach)).await;
    assert!(
        matches!(&selected, Report::Selected(_, Selected::Lines { file: said, first: 4, last: 6 }) if *said == file),
        "{selected:?}"
    );
    // Once the cursor has left those lines the selection is over.
    nvim.run_lua(
        "vim.cmd.wincmd('h')
         vim.cmd('normal! 9G')
         vim.cmd.wincmd('l')",
    );
    let line = carry(&nvim, Order::Select(Want::Attach)).await;
    assert!(
        matches!(
            &line,
            Report::Selected(
                _,
                Selected::Lines {
                    first: 9,
                    last: 9,
                    ..
                }
            )
        ),
        "{line:?}"
    );
    // Opening a line to work at goes to the window beside the terminal.
    let visit = Order::Visit(nvim.piece("a.rs", 2, 2, ""));
    assert!(done(&carry(&nvim, visit).await));
    let window = nvim.window();
    assert_eq!(
        (&window[0], &window[1]),
        (&json!(file.to_str().unwrap()), &json!(2))
    );
}

#[tokio::test]
async fn a_neovim_is_found_by_the_socket_it_opened_when_someone_looks_at_it() {
    let (Some(unseen), Some(seen)) = (Instance::start(), Instance::seen()) else {
        return;
    };
    let follower = |instance: &Instance| instance.neovim(Highlight::Derived);
    let haunts = |instance: &Instance| Haunts {
        parent: None,
        run: vec![instance.socket.parent().unwrap().to_owned()],
    };
    // One a plugin runs, with no interface, is passed over.
    let fault = follower(&unseen)
        .probe_in(&haunts(&unseen))
        .await
        .unwrap_err();
    assert_eq!(fault.trouble, Trouble::Refused);
    assert_eq!(fault.to_string(), "no running Neovim was found.");
    assert_eq!(
        follower(&seen).probe_in(&haunts(&seen)).await,
        Ok(Paint::Set)
    );
    // Both under one directory: the one with an interface answers, whichever is newer.
    let both = Haunts {
        parent: None,
        run: [&unseen, &seen]
            .map(|instance| instance.socket.parent().unwrap().to_owned())
            .to_vec(),
    };
    assert_eq!(follower(&seen).probe_in(&both).await, Ok(Paint::Set));
    assert_eq!(
        seen.lua("return vim.g.quack_highlight ~= nil"),
        json!(true),
        "the one someone looks at was asked"
    );
    assert_eq!(unseen.lua("return vim.g.quack_highlight"), Value::Null);
    // The Neovim quack runs inside is asked wherever else one may be, seen or not.
    let inside = Haunts {
        parent: Some(unseen.address()),
        run: both.run.clone(),
    };
    assert_eq!(follower(&seen).probe_in(&inside).await, Ok(Paint::Set));
    assert_eq!(
        unseen.lua("return vim.g.quack_highlight ~= nil"),
        json!(true)
    );
}
