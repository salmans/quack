//! The Emacs follower against a real Emacs: each test starts `emacs -Q` as a daemon of its own on
//! a socket in a temporary directory, and stops it at the end. Without `emacs` on PATH the tests
//! say so and pass.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use host::{Delta, Hunk, Span};
use tempfile::TempDir;
use tui::Old;

use super::{
    Emacs, Follower, Marks, Order, Paint, Piece, Pointed, Report, Selected, Server, Trouble, Want,
};
use crate::follow::emacs::lisp;
use crate::highlight::Highlight;

/// An Emacs daemon of the test's own, and a workspace beside it.
struct Daemon {
    socket: PathBuf,
    root: PathBuf,
    _dir: TempDir,
}

impl Daemon {
    /// A daemon, or `None` when Emacs is not installed. Its terminal frames show 256 colours.
    fn start() -> Option<Daemon> {
        Self::with(None)
    }

    /// A daemon whose terminal frames show every colour, as `COLORTERM=truecolor` tells Emacs.
    fn true_colour() -> Option<Daemon> {
        Self::with(Some("truecolor"))
    }

    fn with(colorterm: Option<&str>) -> Option<Daemon> {
        if Command::new("emacs").arg("--version").output().is_err() {
            eprintln!("emacs is not on PATH, so this test of the Emacs follower is skipped.");
            return None;
        }
        let dir = tempfile::tempdir().unwrap();
        // Emacs keeps its socket only in a directory no one else can enter.
        let private = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(dir.path(), private).unwrap();
        let socket = dir.path().join("server");
        let root = dir.path().join("ws");
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let mut emacs = Command::new("emacs");
        emacs.env_remove("COLORTERM");
        if let Some(colorterm) = colorterm {
            emacs.env("COLORTERM", colorterm);
        }
        let status = emacs
            .arg("-Q")
            .arg(format!("--daemon={}", socket.display()))
            .output()
            .unwrap();
        assert!(status.status.success(), "{status:?}");
        Some(Daemon {
            socket,
            root,
            _dir: dir,
        })
    }

    fn follower(&self) -> Follower {
        Follower::Emacs(self.emacs(Highlight::Derived))
    }

    fn emacs(&self, highlight: Highlight) -> Emacs {
        Emacs {
            server: Server::Named(self.socket.display().to_string()),
            highlight,
        }
    }

    /// What the probe makes of the highlight spelled `spelled`.
    async fn probe(&self, spelled: &str) -> Paint {
        let highlight = match spelled {
            "" => Highlight::Derived,
            spelled => Highlight::parse(spelled).unwrap(),
        };
        self.emacs(highlight).probe().await.unwrap()
    }

    /// An attribute of `quack-piece` as Emacs prints it, on the selected frame.
    fn face(&self, attribute: &str) -> String {
        self.eval(&format!("(face-attribute 'quack-piece {attribute})"))
    }

    /// A terminal frame of the daemon's own, on a pseudo-terminal that a Python script holds,
    /// selected, with `colours` as the default background and foreground a theme gives; `None`
    /// without Python. It says how many colours the frame shows.
    fn tty(&self, colours: Option<(&str, &str)>) -> Option<(Tty, String)> {
        if Command::new("python3").arg("--version").output().is_err() {
            eprintln!("python3 is not on PATH, so no terminal frame is made for this test.");
            return None;
        }
        let script = self.root.join("../hold.py");
        std::fs::write(&script, HOLD).unwrap();
        let child = Command::new("python3")
            .arg("-I")
            .arg(&script)
            .arg(&self.socket)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let tty = Tty(child);
        let find = "(seq-find (lambda (f) (and (eq (framep f) t) (not (equal (terminal-name \
                    (frame-terminal f)) \"initial_terminal\")))) (frame-list))";
        let started = Instant::now();
        while self.eval(find) == "nil" {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "no terminal frame"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        let colours = match colours {
            Some((back, fore)) => format!(
                "(face-spec-set 'default '((t :background {} :foreground {})))",
                lisp(back),
                lisp(fore)
            ),
            None => String::new(),
        };
        let cells = self.eval(&format!(
            "(let ((f {find})) (select-frame f) {colours} (display-color-cells f))"
        ));
        Some((tty, cells))
    }

    /// What Emacs prints for `form`.
    fn eval(&self, form: &str) -> String {
        let output = Command::new("emacsclient")
            .arg(format!("--socket-name={}", self.socket.display()))
            .arg("--eval")
            .arg(form)
            .output()
            .unwrap();
        assert!(output.status.success(), "{form}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// The string Emacs gives for `form`, unquoted; it must hold no quote or backslash.
    fn text(&self, form: &str) -> String {
        let printed = self.eval(form);
        let text = printed.trim_matches('"');
        assert!(!text.contains(['"', '\\']), "{printed}");
        text.to_owned()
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

    /// The selected window's buffer's file, point's line, and the window's first line.
    fn window(&self) -> String {
        self.text(
            "(let ((w (frame-selected-window))) (with-current-buffer (window-buffer w) \
             (format \"%s %d %d\" (buffer-file-name) (line-number-at-pos (window-point w)) \
             (line-number-at-pos (window-start w)))))",
        )
    }

    /// Every `quack-piece` overlay in every buffer, as "buffer first-line last-line help".
    fn overlays(&self) -> String {
        self.eval(
            "(mapconcat #'identity (apply #'append (mapcar (lambda (b) (with-current-buffer b \
             (save-restriction (widen) (mapcar (lambda (o) (format \"%s %d %d %S\" (buffer-name b) \
             (line-number-at-pos (overlay-start o)) (line-number-at-pos (1- (overlay-end o))) \
             (overlay-get o 'help-echo))) (seq-filter (lambda (o) (overlay-get o 'quack-piece)) \
             (overlays-in (point-min) (point-max))))))) (buffer-list))) \"|\")",
        )
    }
}

/// Holds a pseudo-terminal running `emacsclient -t` and reads what Emacs draws on it.
const HOLD: &str = "import os, pty, select, sys, time
pid, fd = pty.fork()
if pid == 0:
    env = dict(os.environ, TERM='xterm-256color')
    os.execvpe('emacsclient', ['emacsclient', '-t', '--socket-name=' + sys.argv[1]], env)
end = time.time() + 60
while time.time() < end:
    if select.select([fd], [], [], 0.2)[0]:
        try:
            os.read(fd, 65536)
        except OSError:
            break
";

/// The process that holds a terminal frame, stopped when the test ends.
struct Tty(std::process::Child);

impl Drop for Tty {
    fn drop(&mut self) {
        let _stopped = self.0.kill();
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _stopped = Command::new("emacsclient")
            .arg(format!("--socket-name={}", self.socket.display()))
            .arg("--eval")
            .arg("(kill-emacs)")
            .output();
    }
}

/// No change to mark.
fn plain() -> Marks {
    Marks {
        delta: Delta::Unchanged,
        old: Old::Brief,
    }
}

async fn carry(daemon: &Daemon, order: Order) -> Report {
    daemon.follower().carry(&order).await.unwrap()
}

fn done(report: &Report) -> bool {
    matches!(report, Report::Done)
}

#[tokio::test]
async fn a_piece_is_shown_in_the_selected_window_under_one_overlay() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    let file = daemon.file("a.rs", 100);
    let before = std::fs::read(&file).unwrap();
    assert!(done(
        &carry(
            &daemon,
            Order::Show(daemon.piece("a.rs", 40, 45, "the piece"), plain())
        )
        .await
    ));
    assert_eq!(daemon.window(), format!("{} 40 33", file.display()));
    assert_eq!(daemon.overlays(), "\"a.rs 40 45 \\\"the piece\\\"\"");
    assert_eq!(
        daemon.eval("(buffer-modified-p (get-buffer \"a.rs\"))"),
        "nil"
    );
    assert_eq!(std::fs::read(&file).unwrap(), before);

    // The same piece again changes nothing.
    assert!(done(
        &carry(
            &daemon,
            Order::Show(daemon.piece("a.rs", 40, 45, "the piece"), plain())
        )
        .await
    ));
    assert_eq!(daemon.overlays(), "\"a.rs 40 45 \\\"the piece\\\"\"");
}

#[tokio::test]
async fn a_piece_in_another_file_moves_the_overlay_and_clearing_removes_it() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    let first = daemon.file("a.rs", 50);
    let second = daemon.file("b.rs", 50);
    let bytes = (
        std::fs::read(&first).unwrap(),
        std::fs::read(&second).unwrap(),
    );
    assert!(done(
        &carry(
            &daemon,
            Order::Show(daemon.piece("a.rs", 3, 4, "one"), plain())
        )
        .await
    ));
    assert!(done(
        &carry(
            &daemon,
            Order::Show(daemon.piece("b.rs", 1, 9, "two"), plain())
        )
        .await
    ));
    assert_eq!(daemon.overlays(), "\"b.rs 1 9 \\\"two\\\"\"");
    assert_eq!(daemon.window(), format!("{} 1 1", second.display()));
    assert!(done(&carry(&daemon, Order::Clear).await));
    assert_eq!(daemon.overlays(), "\"\"");
    assert!(done(&carry(&daemon, Order::Clear).await));
    assert_eq!(
        daemon.eval("(list (buffer-modified-p (get-buffer \"a.rs\")) (buffer-modified-p (get-buffer \"b.rs\")))"),
        "(nil nil)"
    );
    assert_eq!(
        (
            std::fs::read(&first).unwrap(),
            std::fs::read(&second).unwrap()
        ),
        bytes
    );
}

#[tokio::test]
async fn a_modified_buffer_is_not_reverted_and_still_goes_to_the_lines() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    let file = daemon.file("a.rs", 60);
    let form = format!(
        "(with-current-buffer (find-file-noselect {}) (goto-char (point-min)) (insert \"unsaved\\n\") \
         (buffer-modified-p))",
        lisp(&file.display().to_string())
    );
    assert_eq!(daemon.eval(&form), "t");
    std::fs::write(&file, "changed on disk\n").unwrap();
    assert!(done(
        &carry(
            &daemon,
            Order::Show(daemon.piece("a.rs", 20, 22, "kept"), plain())
        )
        .await
    ));
    assert_eq!(
        daemon.eval(
            "(with-current-buffer \"a.rs\" (list (buffer-modified-p) (buffer-substring 1 8)))"
        ),
        "(t \"unsaved\")"
    );
    assert_eq!(daemon.window(), format!("{} 20 13", file.display()));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed on disk\n");
    assert_eq!(
        daemon.eval("(with-current-buffer \"a.rs\" buffer-read-only)"),
        "nil"
    );
}

#[tokio::test]
async fn hostile_file_names_and_titles_arrive_whole() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    let name = "we\"ird \\ né (1) 😀.rs";
    let file = daemon.file(name, 10);
    let title = "a \"quoted\" \\ title\nwith ünïcode and (parens)";
    assert!(done(
        &carry(
            &daemon,
            Order::Show(daemon.piece(name, 2, 3, title), plain())
        )
        .await
    ));
    assert_eq!(
        daemon.eval("(let ((w (frame-selected-window))) (buffer-file-name (window-buffer w)))"),
        format!("{:?}", file.display().to_string())
    );
    let help = daemon.eval(
        "(let ((o (car (seq-filter (lambda (o) (overlay-get o 'quack-piece)) \
         (with-current-buffer (window-buffer (frame-selected-window)) (overlays-in 1 (point-max))))))) \
         (overlay-get o 'help-echo))",
    );
    assert_eq!(help, format!("{title:?}"));
}

#[tokio::test]
async fn the_selection_is_the_active_region_or_points_line() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    let name = "src é.rs";
    std::fs::create_dir(daemon.root.join("dir")).unwrap();
    let file = daemon.file(name, 30);
    assert!(done(
        &carry(
            &daemon,
            Order::Show(daemon.piece(name, 12, 14, "t"), plain())
        )
        .await
    ));
    let Report::Selected(_, selected) = carry(&daemon, Order::Select(Want::Attach)).await else {
        panic!("no selection");
    };
    assert_eq!(
        selected,
        Selected::Lines {
            file: file.clone(),
            first: 12,
            last: 12
        }
    );
    // A region from line 5 to the start of line 9 is lines 5 to 8.
    daemon.eval(
        "(with-selected-window (frame-selected-window) (transient-mark-mode 1) \
         (goto-char (point-min)) (forward-line 4) (push-mark (point) t t) (forward-line 4))",
    );
    let Report::Selected(_, selected) = carry(&daemon, Order::Select(Want::Attach)).await else {
        panic!("no selection");
    };
    assert_eq!(
        selected,
        Selected::Lines {
            file,
            first: 5,
            last: 8
        }
    );
    daemon.eval("(set-window-buffer (frame-selected-window) (get-buffer-create \"*scratch*\"))");
    let Report::Selected(_, selected) = carry(&daemon, Order::Select(Want::Attach)).await else {
        panic!("no selection");
    };
    assert_eq!(selected, Selected::Nothing);
}

#[tokio::test]
async fn a_missing_file_is_refused_and_visiting_goes_to_the_line() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    let fault = daemon
        .follower()
        .carry(&Order::Show(daemon.piece("gone.rs", 1, 2, "t"), plain()))
        .await
        .unwrap_err();
    assert_eq!(fault.trouble, Trouble::Refused);
    assert!(
        fault.to_string().contains("gone.rs cannot be read"),
        "{fault}"
    );
    let file = daemon.file("a.rs", 40);
    assert!(done(
        &carry(&daemon, Order::Visit(daemon.piece("a.rs", 30, 31, "t"))).await
    ));
    assert!(
        daemon
            .window()
            .starts_with(&format!("{} 30 ", file.display()))
    );
    assert_eq!(daemon.overlays(), "\"\"");
}

#[tokio::test]
async fn the_probe_answers_and_a_missing_server_fails_fast() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    assert_eq!(daemon.follower().probe().await, Ok(Paint::Set));
    let missing = Emacs {
        server: Server::Named(daemon.root.join("no-server").display().to_string()),
        highlight: Highlight::Derived,
    };
    let started = Instant::now();
    let fault = missing.probe().await.unwrap_err();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(fault.trouble, Trouble::Refused);
    assert!(fault.to_string().contains("can't find socket"), "{fault}");
}

#[tokio::test]
async fn sending_the_definitions_again_and_again_changes_nothing() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    daemon.file("a.rs", 10);
    for _ in 0..3 {
        assert!(done(
            &carry(
                &daemon,
                Order::Show(daemon.piece("a.rs", 2, 3, "t"), plain())
            )
            .await
        ));
    }
    assert_eq!(daemon.overlays(), "\"a.rs 2 3 \\\"t\\\"\"");
    assert_eq!(daemon.eval("(length (overlays-in 1 (point-max)))"), "0");
}

/// The red, green and blue of `#rrggbb`.
fn rgb(printed: &str) -> [u32; 3] {
    let hex = printed.trim_matches('"').trim_start_matches('#');
    assert_eq!(hex.len(), 6, "{printed}");
    [0, 2, 4].map(|at| u32::from_str_radix(&hex[at..at + 2], 16).unwrap())
}

/// Asserts that `shade` lies between `back` and `fore` on every channel, nearer `back`.
fn calm(shade: &str, back: &str, fore: &str) {
    let (shade, back, fore) = (rgb(shade), rgb(back), rgb(fore));
    for n in 0..3 {
        let (low, high) = (back[n].min(fore[n]), back[n].max(fore[n]));
        assert!(
            (low..=high).contains(&shade[n]),
            "{shade:?} {back:?} {fore:?}"
        );
        assert!(
            shade[n].abs_diff(back[n]) <= shade[n].abs_diff(fore[n]),
            "{shade:?} {back:?} {fore:?}"
        );
    }
}

#[tokio::test]
async fn with_no_colours_known_the_derived_highlight_inherits_a_quiet_face() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    assert_eq!(daemon.probe("").await, Paint::Set);
    assert_eq!(daemon.face(":inherit"), "fringe");
    assert_eq!(daemon.face(":background"), "unspecified");
}

#[tokio::test]
async fn a_terminal_frame_with_unknown_colours_inherits_the_quiet_face() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    let Some((_tty, cells)) = daemon.tty(None) else {
        return;
    };
    assert_eq!(cells, "256");
    assert_eq!(daemon.probe("").await, Paint::Set);
    assert_eq!(daemon.face(":inherit"), "fringe");
}

#[tokio::test]
async fn the_derived_highlight_lies_between_a_terminal_frames_colours_nearer_the_background() {
    let cases = [
        (Daemon::start(), "256", "#1c1c1c", "#d0d0d0", "#373737"),
        (
            Daemon::true_colour(),
            "16777216",
            "#282c34",
            "#bbc2cf",
            "#3e424b",
        ),
        (
            Daemon::true_colour(),
            "16777216",
            "#ffffff",
            "#000000",
            "#d9d9d9",
        ),
    ];
    for (daemon, colours, back, fore, expected) in cases {
        let Some(daemon) = daemon else {
            return;
        };
        let Some((_tty, cells)) = daemon.tty(Some((back, fore))) else {
            return;
        };
        assert_eq!(cells, colours);
        assert_eq!(daemon.probe("").await, Paint::Set);
        let shade = daemon.face(":background");
        assert_eq!(shade, format!("{expected:?}"));
        calm(&shade, back, fore);
        assert_eq!(daemon.face(":extend"), "t");
    }
}

#[tokio::test]
async fn a_colour_or_a_face_setting_defines_the_face_and_a_new_setting_replaces_quacks_own() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    assert_eq!(daemon.probe("#2a3340").await, Paint::Set);
    assert_eq!(daemon.face(":background"), "\"#2a3340\"");
    assert_eq!(daemon.probe("navy").await, Paint::Set);
    assert_eq!(daemon.face(":background"), "\"navy\"");
    assert_eq!(daemon.probe("face:hl-line").await, Paint::Set);
    assert_eq!(daemon.face(":inherit"), "hl-line");
    assert_eq!(daemon.face(":background"), "unspecified");
    assert_eq!(daemon.probe("").await, Paint::Set);
    assert_eq!(daemon.face(":inherit"), "fringe");
}

#[tokio::test]
async fn the_face_quacks_earlier_defface_gave_is_quacks_to_replace() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    daemon.eval("(defface quack-piece '((t :inherit highlight :extend t)) \"The piece.\")");
    assert_eq!(daemon.probe("#2a3340").await, Paint::Set);
    assert_eq!(daemon.face(":background"), "\"#2a3340\"");
}

#[tokio::test]
async fn the_owners_own_face_is_never_replaced() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    daemon.eval("(defface quack-piece '((t :background \"dark red\")) \"Mine.\")");
    assert_eq!(daemon.probe("#2a3340").await, Paint::Owners);
    assert_eq!(daemon.face(":background"), "\"dark red\"");
    daemon.file("a.rs", 10);
    assert!(done(
        &carry(
            &daemon,
            Order::Show(daemon.piece("a.rs", 2, 3, "t"), plain())
        )
        .await
    ));
    assert_eq!(daemon.face(":background"), "\"dark red\"");
}

#[tokio::test]
async fn a_face_the_owner_changed_after_quack_defined_it_is_kept() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    assert_eq!(daemon.probe("#2a3340").await, Paint::Set);
    daemon.eval("(set-face-attribute 'quack-piece nil :background \"dark green\")");
    assert_eq!(daemon.probe("#2a3340").await, Paint::Owners);
    assert_eq!(daemon.probe("navy").await, Paint::Owners);
    assert_eq!(daemon.face(":background"), "\"dark green\"");
}

#[tokio::test]
async fn a_customization_made_before_quack_defines_the_face_wins() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    daemon.eval("(custom-set-faces '(quack-piece ((t :background \"dark blue\"))))");
    daemon.probe("#2a3340").await;
    assert_eq!(daemon.face(":background"), "\"dark blue\"");
    assert_eq!(daemon.probe("navy").await, Paint::Owners);
    assert_eq!(daemon.face(":background"), "\"dark blue\"");
}

#[tokio::test]
async fn an_unknown_colour_is_reported_by_the_probe_alone_and_derived_meanwhile() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    assert_eq!(daemon.probe("notacolour").await, Paint::Unknown);
    assert_eq!(daemon.face(":inherit"), "fringe");
    daemon.file("a.rs", 10);
    let emacs = Follower::Emacs(daemon.emacs(Highlight::parse("notacolour").unwrap()));
    for _ in 0..2 {
        let shown = emacs
            .carry(&Order::Show(daemon.piece("a.rs", 2, 3, "t"), plain()))
            .await;
        assert!(matches!(shown, Ok(Report::Done)), "{shown:?}");
    }
    let setting = crate::settings::Setting {
        value: Highlight::parse("notacolour").unwrap(),
        source: crate::settings::Source::File,
    };
    let server = Server::Named(daemon.socket.display().to_string());
    let found = super::reach(Some(super::Choice::Emacs(server)), &setting).await;
    let super::Found::Live(_, Some(note)) = found else {
        panic!("no note of the colour");
    };
    assert_eq!(
        note,
        "Emacs does not know the colour \"notacolour\" that the config file gives for the \
         highlight, so the piece is shaded from your Emacs theme instead."
    );
}

/// The marks of the change in the buffer visiting `name`, first to last: each one's lines, its
/// face, and the text before it, signs in the margin as `<sign>`.
fn marks(daemon: &Daemon, name: &str) -> String {
    daemon.text(&format!(
        r#"(with-current-buffer {}
             (mapconcat
              (lambda (o)
                (let ((s (overlay-get o 'before-string)) (out ""))
                  (dotimes (n (length s))
                    (let ((sign (cadr (get-text-property n 'display s))) (c (aref s n)))
                      (setq out (concat out (cond (sign (format "<%s>" (substring-no-properties sign)))
                                                  ((eq c 10) "/")
                                                  (t (string c)))))))
                  (format "%d-%d %s %s" (line-number-at-pos (overlay-start o))
                          (line-number-at-pos (overlay-end o)) (overlay-get o 'face) out)))
              (seq-sort-by #'overlay-start #'<
                           (seq-filter (lambda (o) (overlay-get o 'quack-change))
                                       (overlays-in (point-min) (point-max))))
              " | "))"#,
        lisp(name)
    ))
}

#[tokio::test]
async fn a_change_is_marked_under_the_piece_and_clearing_removes_the_marks() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    let path = daemon.file("a.rs", 20);
    let text = std::fs::read_to_string(&path).unwrap();
    let hunk = |first, added, removed: &[&str]| Hunk {
        first,
        added,
        removed: removed.iter().map(|line| (*line).into()).collect(),
    };
    let edited = |old| Marks {
        delta: Delta::Edited(vec![
            hunk(2, 2, &[]),
            hunk(5, 1, &["old é"]),
            hunk(9, 0, &["far"]),
            hunk(21, 0, &["end"]),
        ]),
        old,
    };
    let piece = daemon.piece("a.rs", 4, 6, "the piece");
    let shown = Order::Show(piece.clone(), edited(Old::Brief));
    assert!(done(&carry(&daemon, shown).await));
    assert_eq!(
        marks(&daemon, "a.rs"),
        "2-3 quack-added <+> | 3-4 quack-added <+> | 5-6 quack-modified <->old é/<~> | \
         9-9 nil <^> | 20-20 nil <_>"
    );
    assert_eq!(daemon.eval("(car (window-margins))"), "1");
    let whole = Order::Mark(piece, edited(Old::Whole));
    assert!(done(&carry(&daemon, whole).await));
    assert_eq!(
        marks(&daemon, "a.rs"),
        "2-3 quack-added <+> | 3-4 quack-added <+> | 5-6 quack-modified <->old é/<~> | \
         9-9 nil <->far/ | 21-21 nil <->end/"
    );
    assert!(done(&carry(&daemon, Order::Clear).await));
    assert_eq!(marks(&daemon, "a.rs"), "");
    assert_eq!(daemon.eval("(or (car (window-margins)) 0)"), "0");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    let modified = daemon.eval("(buffer-modified-p (get-buffer \"a.rs\"))");
    assert_eq!(modified, "nil");
}

#[tokio::test]
async fn a_new_file_is_marked_to_its_end_and_the_next_piece_takes_the_marks_away() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    daemon.file("a.rs", 3);
    daemon.file("b.rs", 3);
    let made = Marks {
        delta: Delta::Created,
        old: Old::Brief,
    };
    let first = Order::Show(daemon.piece("a.rs", 1, 2, "new"), made);
    assert!(done(&carry(&daemon, first).await));
    assert_eq!(
        marks(&daemon, "a.rs"),
        "1-2 nil <+> | 2-3 nil <+> | 3-4 nil <+>"
    );
    let next = Order::Show(daemon.piece("b.rs", 1, 2, "as it was"), plain());
    assert!(done(&carry(&daemon, next).await));
    assert_eq!(marks(&daemon, "a.rs"), "");
}

#[tokio::test]
async fn more_removed_lines_than_one_call_carries_are_shown_in_brief() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    daemon.file("a.rs", 5);
    let marks = |removed| Marks {
        delta: Delta::Edited(vec![Hunk {
            first: 2,
            added: 1,
            removed,
        }]),
        old: Old::Whole,
    };
    for removed in [vec!["x".repeat(100); 9000], vec!["x".repeat(900_000)]] {
        let show = Order::Show(daemon.piece("a.rs", 1, 3, "long"), marks(removed));
        assert!(done(&carry(&daemon, show).await));
    }
}

#[tokio::test]
async fn a_graphical_frame_has_the_marks_in_the_fringe_and_keeps_its_margin() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    daemon.file("a.rs", 5);
    let first = Order::Show(daemon.piece("a.rs", 1, 2, "t"), plain());
    assert!(done(&carry(&daemon, first).await));
    let file = lisp(daemon.root.join("a.rs").to_str().unwrap());
    let signs = daemon.eval(&format!(
        "(cl-letf (((symbol-function 'display-graphic-p) (lambda (&rest _) t))) \
         (quack-mark {file} '((added 1 1 0) (modified 2 1 0 \"old\") (gone 4 0 1))) \
         (list (car (window-margins)) (mapcar (lambda (o) (get-text-property 0 'display \
         (overlay-get o 'before-string))) (reverse quack--marks))))"
    ));
    let signs: Vec<&str> = signs.split_whitespace().collect();
    assert_eq!(
        signs.join(" "),
        "(nil ((left-fringe quack-bar success) (left-fringe quack-bar error) \
         (left-fringe quack-above error)))"
    );
}

#[tokio::test]
async fn the_name_at_point_is_said_with_its_line_and_none_off_a_symbol() {
    let Some(daemon) = Daemon::start() else {
        return;
    };
    let file = daemon.root.join("names.rs");
    std::fs::write(&file, "fn apply() {}\n\nlet total = fold_all(3);\n").unwrap();
    let file = file.canonicalize().unwrap();
    assert!(done(
        &carry(
            &daemon,
            Order::Show(daemon.piece("names.rs", 3, 3, "t"), plain())
        )
        .await
    ));
    daemon.eval(
        "(with-selected-window (frame-selected-window) (goto-char (point-min)) \
         (forward-line 2) (search-forward \"fold\"))",
    );
    let Report::Pointed(pointed) = carry(&daemon, Order::Point).await else {
        panic!("no answer for the point");
    };
    assert_eq!(
        pointed,
        Pointed::Name {
            name: "fold_all".into(),
            file,
            line: 3
        }
    );
    daemon.eval(
        "(with-selected-window (frame-selected-window) (goto-char (point-min)) (forward-line 1))",
    );
    let Report::Pointed(pointed) = carry(&daemon, Order::Point).await else {
        panic!("no answer for the point");
    };
    assert_eq!(pointed, Pointed::Nothing);
}
