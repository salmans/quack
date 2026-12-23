//! Emacs as the follower, through `emacsclient --eval`. Every form quack sends Emacs is in this
//! file: the definitions in [`DEFINITIONS`], sent with each call so that a restarted server needs
//! nothing else, the face `quack-piece` defined for the owner's highlight, the faces of the lines a
//! change added, modified and removed, and the calls that use them.
//!
//! The face. quack defines `quack-piece` through its defface spec, and records the spec it set
//! and the face's attributes after in the symbol's properties `quack-spec` and
//! `quack-attributes`. The face is quack's to define, and to define again when the highlight or
//! the owner's colours change, while it is undefined, or while its defface spec is the one quack
//! recorded (or the one quack's `defface` set before it recorded any), nothing customizes or
//! themes it, and its attributes are still those recorded. Anything else is the owner's doing,
//! by a `defface` of their own, Customize, a theme or `set-face-attribute`, and quack leaves the
//! face as it is. A customization made before quack first defines the face applies over quack's
//! spec, as it does over any defface.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use host::{Delta, Span};
use tokio::process::Command;
use tui::Old;

use super::{Fault, Marks, Paint, Piece, Pointed, Selected};
use crate::highlight::Highlight;

const PROGRAM: &str = "emacsclient";

/// Defines the `quack-` functions and variables, idempotently, and evaluates to `quack-ready`.
const DEFINITIONS: &str = r##"(progn
  (defconst quack--shade 0.15
    "How far the derived highlight lies from the default background toward the foreground.")

  (defconst quack--quiet 'fringe
    "The face the derived highlight inherits where the frame's default colours are unknown.")

  (defconst quack--earlier '((t :inherit highlight :extend t))
    "The spec quack's own `defface' gave `quack-piece' before quack recorded its specs.")

  (defvar quack--overlay nil
    "The overlay over the piece quack is showing, in whichever buffer it is.")

  (defun quack--window ()
    "The window the owner reads in: the selected one, or the one the minibuffer was entered from."
    (or (minibuffer-selected-window)
        (frame-selected-window (selected-frame))))

  (defun quack--blend (frame)
    "The default background of FRAME moved `quack--shade' of the way toward its foreground, as
#rrggbb; nil when FRAME does not know either colour."
    (let ((back (color-values (face-background 'default frame) frame))
          (fore (color-values (face-foreground 'default frame) frame)))
      (when (and back fore)
        (apply #'format "#%02x%02x%02x"
               (mapcar (lambda (n)
                         (round (+ (* (nth n back) (- 1 quack--shade))
                                   (* (nth n fore) quack--shade))
                                257.0))
                       '(0 1 2))))))

  (defun quack--known (highlight frame)
    "Whether HIGHLIGHT names no colour, or a colour FRAME knows."
    (or (not (eq (car highlight) 'colour))
        (color-defined-p (cadr highlight) frame)))

  (defun quack--spec (highlight frame)
    "The spec for HIGHLIGHT, (derived), (colour NAME) or (face FACE), on FRAME; an unknown
colour is derived."
    (let ((shade (quack--blend frame)))
      (cond ((eq (car highlight) 'face)
             `((t :inherit ,(cadr highlight) :extend t)))
            ((and (eq (car highlight) 'colour) (quack--known highlight frame))
             `((t :background ,(cadr highlight) :extend t)))
            (shade `((t :background ,shade :extend t)))
            (t `((t :inherit ,quack--quiet :extend t))))))

  (defun quack--attributes (frame)
    "The attributes of `quack-piece' on FRAME that a spec of quack's sets."
    (mapcar (lambda (attribute) (face-attribute 'quack-piece attribute frame))
            '(:background :inherit :extend)))

  (defun quack--ours-p (frame)
    "Whether `quack-piece' is quack's to define: undefined, or as quack last left it on FRAME."
    (let ((spec (get 'quack-piece 'face-defface-spec)))
      (or (null spec)
          (and (member spec (list (get 'quack-piece 'quack-spec) quack--earlier))
               (not (or (get 'quack-piece 'saved-face)
                        (get 'quack-piece 'customized-face)
                        (get 'quack-piece 'theme-face)
                        (get 'quack-piece 'face-override-spec)))
               (or (null (get 'quack-piece 'quack-attributes))
                   (equal (quack--attributes frame) (get 'quack-piece 'quack-attributes)))))))

  (defun quack--face (highlight)
    "Defines `quack-piece' for HIGHLIGHT while it is quack's to define, and says what came of it:
`quack-owners' when it is the owner's, `quack-unknown-colour' when HIGHLIGHT names a colour Emacs
does not know, else `quack-defined'."
    (let ((frame (window-frame (quack--window))))
      (if (not (quack--ours-p frame))
          'quack-owners
        (let ((spec (quack--spec highlight frame)))
          (unless (equal spec (get 'quack-piece 'face-defface-spec))
            (face-spec-set 'quack-piece spec 'face-defface-spec)
            (set-face-documentation
             'quack-piece
             "The piece of code quack is showing. Define or customize it to choose its look.")
            (put 'quack-piece 'quack-spec spec))
          (put 'quack-piece 'quack-attributes (quack--attributes frame))
          (if (quack--known highlight frame) 'quack-defined 'quack-unknown-colour)))))

  (defun quack--visit (file)
    "The buffer visiting FILE: the one there is, as it is, or a new one made without questions."
    (unless (file-readable-p file)
      (error "%s cannot be read" file))
    (or (find-buffer-visiting file)
        (let ((enable-local-variables :safe)
              (enable-local-eval nil)
              (large-file-warning-threshold nil)
              (vc-follow-symlinks t))
          (find-file-noselect file t))))

  (defun quack--line (buffer line)
    "The position where LINE of BUFFER starts, counted in the whole buffer."
    (with-current-buffer buffer
      (save-restriction
        (widen)
        (save-excursion
          (goto-char (point-min))
          (forward-line (1- line))
          (point)))))

  (defun quack--show-buffer (window buffer start)
    "Shows BUFFER in WINDOW with point at START."
    (unless (eq (window-buffer window) buffer)
      (set-window-buffer window buffer))
    (set-window-point window start))

  (defun quack-show (file first last title)
    "Shows lines FIRST to LAST of FILE in the owner's window, highlighted, near its top third."
    (let* ((buffer (quack--visit file))
           (window (quack--window))
           (start (quack--line buffer first))
           (end (quack--line buffer (1+ last))))
      (if (overlayp quack--overlay)
          (move-overlay quack--overlay start end buffer)
        (setq quack--overlay (make-overlay start end buffer)))
      (overlay-put quack--overlay 'face 'quack-piece)
      (overlay-put quack--overlay 'quack-piece t)
      (overlay-put quack--overlay 'help-echo title)
      (quack--show-buffer window buffer start)
      (let* ((height (window-body-height window))
             (above (max 0 (min (/ height 3) (- height (- last first) 2)))))
        (set-window-start window (quack--line buffer (max 1 (- first above)))))
      (unless (active-minibuffer-window)
        (let ((message-log-max nil))
          (message "quack: %s, lines %d to %d" title first last)))
      'quack-shown))

  (require 'diff-mode)

  (defface quack-added '((t :inherit diff-added :extend t))
    "Lines the change under review added.")

  (defface quack-modified '((t :inherit diff-changed :extend t))
    "Lines the change under review modified.")

  (defface quack-removed '((t :inherit diff-removed :extend t))
    "Lines the change under review removed, shown where they stood.")

  (defvar quack--marks nil
    "The overlays that mark what the change under review did to the file quack is showing.")

  (defvar quack--margin nil
    "The buffer whose left margin quack widened for the marks and the width it had, or nil.")

  (when (fboundp 'define-fringe-bitmap)
    (define-fringe-bitmap 'quack-bar [224] nil nil '(center t))
    (define-fringe-bitmap 'quack-dashes [224 224 224 0 0] nil nil '(center t))
    (define-fringe-bitmap 'quack-above [255 255] nil nil 'top)
    (define-fringe-bitmap 'quack-below [255 255] nil nil 'bottom))

  (defun quack--widen (buffer width)
    "Gives BUFFER and the windows that show it a left margin of WIDTH columns."
    (with-current-buffer buffer
      (setq-local left-margin-width width))
    (dolist (window (get-buffer-window-list buffer nil t))
      (set-window-margins window width (cdr (window-margins window)))))

  (defun quack--unmark ()
    "Removes every mark of a change, and the margin made for them."
    (mapc #'delete-overlay quack--marks)
    (setq quack--marks nil)
    (when (buffer-live-p (car quack--margin))
      (quack--widen (car quack--margin) (cdr quack--margin)))
    (setq quack--margin nil))

  (defun quack--sign (bitmap character face)
    "A string that puts BITMAP in the left fringe, or CHARACTER in the margin of a terminal."
    (propertize " " 'display
                (if (display-graphic-p (window-frame (quack--window)))
                    (list 'left-fringe bitmap face)
                  (list '(margin left-margin) (propertize character 'face face)))))

  (defun quack--mark (start end face text)
    "Marks START to END of the current buffer with FACE, under the piece, after TEXT."
    (let ((overlay (make-overlay start end)))
      (overlay-put overlay 'priority -60)
      (overlay-put overlay 'face face)
      (overlay-put overlay 'before-string text)
      (overlay-put overlay 'quack-change t)
      (push overlay quack--marks)))

  (defun quack--old (lines rest)
    "LINES the change removed as text to show, and how many more there are when REST is not 0."
    (let ((sign (quack--sign 'quack-bar "-" 'error)))
      (concat
       (mapconcat (lambda (line)
                    (concat sign (propertize (concat line "\n") 'face 'quack-removed)))
                  lines "")
       (if (or (null lines) (zerop rest))
           ""
         (concat sign
                 (propertize (format "\u2026 %d more removed lines\n" rest)
                             'face '(italic quack-removed)))))))

  (defun quack-mark (file hunks)
    "Marks HUNKS in FILE, each (KIND FIRST ADDED REST LINE...), in place of the marks before.
KIND is `made' for a whole new file, `added', `modified', or `gone' when only lines were removed.
ADDED lines start at line FIRST; the LINEs, and REST more, were removed before it."
    (quack--unmark)
    (when hunks
      (let ((buffer (quack--visit file)))
        (unless (or (display-graphic-p (window-frame (quack--window)))
                    (> (buffer-local-value 'left-margin-width buffer) 0))
          (setq quack--margin
                (cons buffer (buffer-local-value 'left-margin-width buffer)))
          (quack--widen buffer 1))
        (with-current-buffer buffer
          (save-excursion
            (save-restriction
              (widen)
              (pcase-dolist (`(,kind ,first ,added ,rest . ,lines) hunks)
                (goto-char (quack--line buffer first))
                (let ((old (quack--old lines rest)))
                  (if (eq kind 'gone)
                      (cond (lines
                             (quack--mark (point) (point) nil
                                          (if (bolp) old (concat "\n" old))))
                            ((and (eobp) (not (bobp)))
                             (forward-line (if (bolp) -1 0))
                             (quack--mark (point) (point) nil
                                          (quack--sign 'quack-below "_" 'error)))
                            (t
                             (quack--mark (point) (point) nil
                                          (quack--sign 'quack-above "^" 'error))))
                    (let ((sign (if (eq kind 'modified)
                                    (quack--sign 'quack-dashes "~" 'warning)
                                  (quack--sign 'quack-bar "+" 'success)))
                          (face (pcase kind
                                  ('added 'quack-added)
                                  ('modified 'quack-modified))))
                      (while (and (> added 0) (not (eobp)))
                        (let ((start (point)))
                          (forward-line 1)
                          (quack--mark start (point) face (concat old sign))
                          (setq old nil added (1- added)))))))))))))
    'quack-marked)

  (defun quack-clear ()
    "Removes the highlight of the piece quack was showing, and the marks of the change."
    (when (overlayp quack--overlay)
      (delete-overlay quack--overlay))
    (quack--unmark)
    'quack-cleared)

  (defun quack-visit (file line)
    "Shows FILE at LINE in the owner's window and gives its frame the focus when it is graphical."
    (let* ((buffer (quack--visit file))
           (window (quack--window))
           (frame (window-frame window)))
      (quack--show-buffer window buffer (quack--line buffer line))
      (when (display-graphic-p frame)
        (select-frame-set-input-focus frame))
      'quack-visited))

  (defun quack--hex (text)
    "The UTF-8 bytes of TEXT in hexadecimal."
    (mapconcat (lambda (byte) (format "%02x" byte))
               (encode-coding-string text 'utf-8) ""))

  (defun quack-selection ()
    "\"FIRST LAST FILE\" for the active region of the owner's window, else for point's line, with
FILE in hexadecimal; nil when the window shows no file."
    (let* ((window (quack--window))
           (buffer (window-buffer window))
           (file (buffer-file-name buffer)))
      (when file
        (with-current-buffer buffer
          (save-restriction
            (widen)
            (let* ((point (window-point window))
                   (mark (and (region-active-p) (mark t)))
                   (from (min point (or mark point)))
                   (to (max point (or mark point)))
                   (to (if (and (> to from)
                                (save-excursion (goto-char to) (bolp)))
                           (1- to)
                         to)))
              (format "%d %d %s"
                      (line-number-at-pos from t)
                      (line-number-at-pos to t)
                      (quack--hex file))))))))

  (defun quack-point ()
    "\"LINE FILE NAME\" for the symbol at point in the owner's window, with FILE and NAME in
hexadecimal; nil when the window shows no file or point is on no symbol."
    (let* ((window (quack--window))
           (buffer (window-buffer window))
           (file (buffer-file-name buffer)))
      (when file
        (with-current-buffer buffer
          (save-excursion
            (save-restriction
              (widen)
              (goto-char (window-point window))
              (let ((name (thing-at-point 'symbol t)))
                (when name
                  (format "%d %s %s"
                          (line-number-at-pos (point) t)
                          (quack--hex file)
                          (quack--hex name))))))))))

  'quack-ready)"##;

/// Which Emacs server to ask: the one `emacsclient` finds by itself, or one by name or socket.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Server {
    Usual,
    Named(String),
}

/// The Emacs that follows: its server, and the highlight its face is defined for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Emacs {
    pub(crate) server: Server,
    pub(crate) highlight: Highlight,
}

impl Emacs {
    /// Whether the server answers, and what came of defining the face.
    pub(super) async fn probe(&self) -> Result<Paint, Fault> {
        let printed = self.eval(&self.face()).await?;
        match printed.as_str() {
            "quack-defined" => Ok(Paint::Set),
            "quack-unknown-colour" => Ok(Paint::Unknown),
            "quack-owners" => Ok(Paint::Owners),
            _ => Err(Fault::refused(format!(
                "Emacs answered the probe with {printed}, which quack does not understand"
            ))),
        }
    }

    pub(super) async fn show(&self, piece: &Piece, marks: &Marks) -> Result<(), Fault> {
        let call = format!(
            "(quack-show {} {} {} {}) {}",
            lisp(&path(&piece.file())),
            piece.span.first,
            piece.span.last,
            lisp(&piece.title),
            marking(piece, marks)
        );
        self.eval(&call).await.map(drop)
    }

    pub(super) async fn mark(&self, piece: &Piece, marks: &Marks) -> Result<(), Fault> {
        self.eval(&marking(piece, marks)).await.map(drop)
    }

    pub(super) async fn clear(&self) -> Result<(), Fault> {
        self.eval("(quack-clear)").await.map(drop)
    }

    pub(super) async fn visit(&self, piece: &Piece) -> Result<(), Fault> {
        let call = format!(
            "(quack-visit {} {})",
            lisp(&path(&piece.file())),
            piece.span.first
        );
        self.eval(&call).await.map(drop)
    }

    pub(super) async fn selection(&self) -> Result<Selected, Fault> {
        let printed = self.eval("(quack-selection)").await?;
        selected(&printed).ok_or_else(|| {
            Fault::refused(format!(
                "Emacs answered the question for its selection with {printed}, which quack does \
                 not understand"
            ))
        })
    }

    pub(super) async fn point(&self) -> Result<Pointed, Fault> {
        let printed = self.eval("(quack-point)").await?;
        pointed(&printed).ok_or_else(|| {
            Fault::refused(format!(
                "Emacs answered the question for the name at point with {printed}, which quack \
                 does not understand"
            ))
        })
    }

    /// The call that defines the face for the highlight.
    fn face(&self) -> String {
        let highlight = match &self.highlight {
            Highlight::Derived => "(list 'derived)".to_owned(),
            Highlight::Colour(colour) => format!("(list 'colour {})", lisp(&colour.spelling())),
            Highlight::Face(face) => format!("(list 'face (intern {}))", lisp(face.name())),
        };
        format!("(quack--face {highlight})")
    }

    /// Evaluates `call` after the definitions and the face's, and gives back what Emacs printed.
    async fn eval(&self, call: &str) -> Result<String, Fault> {
        let mut command = Command::new(PROGRAM);
        if let Server::Named(name) = &self.server {
            command.arg(format!("--socket-name={name}"));
        }
        let output = command
            .arg("--eval")
            .arg(format!("(progn {DEFINITIONS} {} {call})", self.face()))
            .env_remove("ALTERNATE_EDITOR")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|error| Fault::unstarted(PROGRAM, &error))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
        }
        let said = String::from_utf8_lossy(&output.stderr);
        let first = said
            .lines()
            .map(|line| line.trim_start_matches("emacsclient: ").trim())
            .find(|line| !line.is_empty())
            .map_or_else(
                || format!("emacsclient ended with {}", output.status),
                str::to_owned,
            );
        Err(Fault::refused(
            first.replace("*ERROR*: ", "Emacs signalled an error: "),
        ))
    }
}

/// The most bytes of marks one call carries: the system bounds how long an argument may be.
const MOST: usize = 96 * 1024;

/// The call that marks what the change did to the piece's file, with the removed lines that are to
/// show, or fewer of them when they are too many for one call.
fn marking(piece: &Piece, marks: &Marks) -> String {
    let call = |shown| {
        format!(
            "(quack-mark {} '({}))",
            lisp(&path(&piece.file())),
            hunks(&marks.delta, shown, &piece.span)
        )
    };
    [Some(marks.old), Some(Old::Brief)]
        .into_iter()
        .map(call)
        .find(|call| call.len() <= MOST)
        .unwrap_or_else(|| call(None))
}

/// What the change did, as `quack-mark` reads it, with the removed lines that `shown` says, if any.
fn hunks(delta: &Delta, shown: Option<Old>, span: &Span) -> String {
    let edited = match delta {
        // The marks of a new file stop where the file does.
        Delta::Created => return format!("(made 1 {} 0)", u32::MAX),
        Delta::Unchanged | Delta::Deleted(_) => return String::new(),
        Delta::Edited(hunks) => hunks,
    };
    let hunks = edited.iter().map(|hunk| {
        let kind = match (hunk.added, hunk.removed.is_empty()) {
            (0, _) => "gone",
            (_, true) => "added",
            (_, false) => "modified",
        };
        let held = shown.map(|old| old.held(hunk, span));
        let (lines, rest) = held.map_or((&[][..], 0), |held| (held.lines, held.rest));
        let lines: String = lines
            .iter()
            .map(|line| format!(" {}", lisp(line)))
            .collect();
        format!("({kind} {} {} {rest}{lines})", hunk.first, hunk.added)
    });
    hunks.collect::<Vec<_>>().join(" ")
}

/// `text` as an Emacs Lisp string literal in plain ASCII: what is not printable ASCII is escaped
/// by its code point, so no character of a file name or title can end the string or change its
/// meaning.
pub(crate) fn lisp(text: &str) -> String {
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push('"');
    for c in text.chars() {
        match c {
            '"' => literal.push_str("\\\""),
            '\\' => literal.push_str("\\\\"),
            ' '..='~' => literal.push(c),
            other => literal.push_str(&format!("\\U{:08X}", u32::from(other))),
        }
    }
    literal.push('"');
    literal
}

fn path(file: &Path) -> String {
    file.to_string_lossy().into_owned()
}

/// What `quack-selection` printed: `nil`, or `"FIRST LAST HEX"`.
fn selected(printed: &str) -> Option<Selected> {
    if printed == "nil" {
        return Some(Selected::Nothing);
    }
    let inner = printed.strip_prefix('"')?.strip_suffix('"')?;
    let mut words = inner.splitn(3, ' ');
    let first = words.next()?.parse().ok()?;
    let last = words.next()?.parse().ok()?;
    let file = PathBuf::from(String::from_utf8(unhex(words.next()?)?).ok()?);
    Some(Selected::Lines { file, first, last })
}

/// What `quack-point` printed: `nil`, or `"LINE HEX HEX"`.
fn pointed(printed: &str) -> Option<Pointed> {
    if printed == "nil" {
        return Some(Pointed::Nothing);
    }
    let inner = printed.strip_prefix('"')?.strip_suffix('"')?;
    let mut words = inner.splitn(3, ' ');
    let line = words.next()?.parse().ok()?;
    let file = PathBuf::from(String::from_utf8(unhex(words.next()?)?).ok()?);
    let name = String::from_utf8(unhex(words.next()?)?).ok()?;
    Some(Pointed::Name { name, file, line })
}

fn unhex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lisp_string_escapes_quotes_backslashes_and_everything_past_ascii() {
        assert_eq!(lisp("plain name.rs"), r#""plain name.rs""#);
        assert_eq!(lisp(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(lisp("é\n😀"), r#""\U000000E9\U0000000A\U0001F600""#);
    }

    #[test]
    fn the_selection_is_read_from_what_emacs_prints() {
        assert_eq!(selected("nil"), Some(Selected::Nothing));
        assert_eq!(
            selected("\"3 7 2f612062c3a9\""),
            Some(Selected::Lines {
                file: PathBuf::from("/a bé"),
                first: 3,
                last: 7
            })
        );
        assert_eq!(selected("\"3 x 2f\""), None);
        assert_eq!(pointed("nil"), Some(Pointed::Nothing));
        assert_eq!(
            pointed("\"12 2f61 6170706c79\""),
            Some(Pointed::Name {
                name: "apply".into(),
                file: PathBuf::from("/a"),
                line: 12
            })
        );
        assert_eq!(pointed("\"12 2f61\""), None);
        assert_eq!(selected("\"3 7 2\""), None);
    }
}
