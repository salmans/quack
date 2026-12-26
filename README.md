# quack

An interactive code review tool: an AI agent walks the owner through code one piece at a time, findings
collect in a batch, and nothing in the tree changes. The review rules live in a WebAssembly component that
implements one skill; the native host (terminal, files, agent, session log) runs it with wasmtime and knows
nothing about reviews. See `wit/` for the contracts.

## Prerequisites

- Rust (edition 2024, 1.97 or newer) with the `wasm32-unknown-unknown` target
- `wasm-tools` 1.263 or newer and `wac` (`wac-cli`) 0.12 or newer, for the component-model async ABI; `just`
- To build the components, a `clang` that targets `wasm32`, which Apple's does not: `brew install llvm`. It is found
  under Homebrew or on `PATH`, or named in `CC_wasm32_unknown_unknown`

- Claude Code (`claude`) on `PATH`, signed in to a subscription; quack never sets `ANTHROPIC_API_KEY`

## Running a review

```
just components            # builds the review skill into target/quack/review.wasm
cargo build --release -p quack
target/release/quack ~/code/some-repo
```

Or install it, so that `quack` runs from anywhere with no flags:

```
just install               # quack into ~/.cargo/bin, the skill into ~/.local/share/quack/review.wasm
quack ~/code/some-repo
```

`CARGO_INSTALL_ROOT` moves the binary (into its `bin/`) and `XDG_DATA_HOME` moves the skill.

The agent walks you through the code; your editor shows each piece it shows (or, without one, the code pane
does), the conversation streams in the terminal, and the plan and the batch of findings stay on screen.
Nothing in the reviewed tree changes.

To review a pull request on GitHub, start quack in a clone of its repository and name it to the agent: "review
PR 42", `owner/name#42`, or its address. The agent opens it: quack reads what GitHub says of it through your
own `gh` (GitHub's command-line client, signed in with `gh auth login`; quack holds no token), fetches its
head and its base branch with git, and checks the head out in `.quack/changes/pull-42`, a directory git
ignores. Your own checkout, branch and index are not touched; the fetch adds commits to the repository's
store and the checkout is a git worktree, which `git worktree remove .quack/changes/pull-42` takes away.
The review then walks that directory, so its paths start with it. Naming the pull request again later brings
its latest commit.

What reviewers already wrote on the pull request comes with it. A comment on lines the change still has shows
in the feedback pane when the walk reaches those lines, under the heading "Reviewers on the forge" and its
writer's name, with its replies; `batch` sends it to the batch as a finding the agent designs, `dismiss` and
`restore` work as they do for the agent's observations. The conversation, review verdicts and comments on
lines since rewritten go to the agent only.

`/end` closes quack and erases the session instead of saving it: its log, the batch and every other document
it kept, the agent's transcript, and every checkout under `.quack/changes`. Commits already fetched stay in
the repository's store until git collects them. A batch with findings is first copied
to `.quack/batch.md` in the reviewed directory, in place of an earlier one, for a [second look](#a-second-look).

```
quack [review] [--skill <component>] [--kind <code|pr>] [<setting flags>] [<directory>]
quack resume [<session id>] [<setting flags>] [--accept-divergence]
quack list
quack notes [--global]
quack config
quack check [<session id>] [--accept-divergence]
```

- `quack` starts a new session over the directory, the current one by default. The setting flags are
  `--model`, `--follow`, `--theme` and one for each other setting (see [Settings](#settings)); `--model` is passed to
  the agent (`haiku`, `sonnet`, ...).
- A review is one of two kinds. A code review is of your own code, and its batch is your action items. A PR
  review is of someone else's change, and its batch is feedback for its author: the agent gives each finding a
  short comment in plain words, and `/batch` writes `batch.md` as those comments and nothing else, each under
  its file and its lines, the ones that matter most first, ready to post. What you set aside is left out, and quack tells you which comments you
  have not adopted. The rule, the design and the premises behind a comment stay in the batch pane. The agent proposes the kind with the plan from how you name the scope; `--kind code` or `--kind pr`
  says it at launch, and `/kind` changes it until you `/begin`. Either way your word stands over the agent's.
- `quack resume` reopens a session and its agent conversation: the one named, or the latest over the current
  directory. A session whose log no longer replays as recorded (the skill or the reviewed files changed) is
  refused with an explanation; `--accept-divergence` opens it anyway. The conversation pane comes back as
  it was: quack keeps what it showed in the session's directory. A session from before quack kept it opens
  with an empty conversation, which the agent still has.
- `quack check` replays a session against the skill as it is now, without a terminal and without
  starting the agent: the one named, or the latest over the current directory. It says whether the
  session replays as recorded, gives the divergence in the words `resume` would use when it does not,
  and, when it opens (as recorded, or with `--accept-divergence`), prints the skill's status line and
  where the review stands as its panes show it: the piece, the plan, the batch. It exits with 0 when
  the session opened and 1 otherwise, and it writes nothing: the log is read, never opened for
  appending, and a torn last line stays where it is. Run it after rebuilding the skill and before
  resuming a session you care about.
- `quack list` prints each session over the current directory: id, creation time, status line. The status
  line is the one recorded when the session's view last changed; `list` reads it without opening the session.
- The skill component is `--skill`, else `$QUACK_SKILL`; with neither, the first that exists of
  `$XDG_DATA_HOME/quack/review.wasm` (by default `~/.local/share/quack/review.wasm`), where `just install` puts
  it, and `quack/review.wasm` in the directory above the executable's, which is where `just components` puts it
  for a cargo build. When none is found, the error names every place quack looked.
- Sessions live in `$XDG_STATE_HOME/quack/sessions/<id>/`, by default `~/.local/state/quack/sessions/<id>/`:
  the session's header and event log, `model`, `follow` and `status` (the model, the `--follow` choice and
  the latest status line), and in
  `documents/` what the skill keeps, such as `batch.md`.
- On exit quack prints the session id and the command that resumes it.

### Settings

These settings stand from session to session: `model`, `follow`, `theme`, `highlight`, `zoom`,
`changes`, `depth`, `aide`, `blind`, `accent`, `motion` and `reads`, and what the agent may reach, `code`,
`outside`, `folders`, `never`, `git`, `github`, `web` and `sites` (see
[What the agent may reach](#what-the-agent-may-reach)). Each is taken from the first of these that gives it, most specific first:

1. the command-line flag, which is `--` and the setting's name, such as `--model`;
2. what is remembered with the session, on resume: the model and the follow choice are remembered
   whenever a flag gives them, and the follow choice also when `C-x C-e` changes it (the theme, the highlight, the zoom and the marks on changes belong to your
   terminal and your editor, not to the session, and the depth is said to a review once, when it
   starts, so they are not remembered);
3. the environment variable, which is `QUACK_` and the setting's name in capitals, such as
   `QUACK_MODEL` (one set to nothing counts as unset);
4. the config file, `$XDG_CONFIG_HOME/quack/config.toml` (by default `~/.config/quack/config.toml`);
5. quack's default: the agent's own model, Emacs when its server answers, the theme `COLORFGBG`
   suggests, a highlight derived from your Emacs theme, a zoom on the feedback and the batch,
   marks on what a change altered, a standard review, an aide on `haiku`, the agent's read shown at
   once, the sky-blue accent, motion on, the code read with quack's tools, and an agent that reads the
   code, its history and GitHub, asks about files elsewhere and every page of the web, and is given no
   credentials.

`/settings` (or `C-x ,`) opens a box over the review with every setting but the permissions, its value and where the value comes
from, and changes them there:

- `C-n` and `C-p` (or the arrows, or a click) go from setting to setting, and what the selected one does is
  said under the list. `←` and `→` go through its values. `RET` lets you type one, for a setting that takes
  more than a few words.
- For the accent and the highlight, `RET` opens a palette. The screen takes on each colour as you go over it;
  `RET` keeps it, and `C-g` goes back to the one before. A colour can be typed there too, as `#rrggbb`.
- `C-d` puts a setting back to its default, and `C-g` closes the box.
- Each change is saved in the config file at once, and the rest of the file stays as you wrote it. The theme,
  the accent, the highlight, the zoom, the marks on changes and motion also change on screen at once. The models and the editor
  wait for the next start, and the depth and `blind` for the next new review; `/skim` and `/blind on` change the
  one under way. When the environment also gives a setting, which comes first at a start, the box says so.

Every place spells a value the same way. `quack config` opens the file in `$VISUAL` or `$EDITOR`,
making it first when it is missing, with every setting commented out under a line saying what it
does and the values it takes, and prints its path when the editor exits:

```toml
# quack's settings. Each is optional: remove the # before one to set it. A command-line
# flag, a session's remembered choice and a QUACK_ environment variable come first.

# The model the agent runs: haiku, sonnet, opus, or a full model name.
# model = "sonnet"

# Where you read the code: emacs, emacs:<server name or socket>, none, or a command template with {file}, {first}, {last} and {title}.
# follow = "emacs"

# The code pane's colours, for a dark or a light terminal: dark or light.
# theme = "dark"

# The highlight over the piece in Emacs and the code pane: a colour as #rrggbb or a colour name, or face:<emacs face> to inherit that face.
# highlight = "#2a3340"

# The panes that fill the screen for as long as they have focus: pane ids separated by commas, as the review's code, plan, synopsis, feedback and batch, or none.
# zoom = "feedback, batch"

# Whether a review of a change marks the lines it changed, in Emacs and the code pane, and shows the lines it removed: on or off.
# changes = "off"

# How deep a new review goes, which /skim, /standard and /thorough change while it runs: skim, standard or thorough.
# depth = "skim"

# The model of the aide, the second agent that finds the code you dig into and answers /help questions: haiku, sonnet, opus, a full model name, or off for no aide, when the agent itself runs those errands.
# aide = "off"

# Whether a new review hides the agent's read of each piece until you have said what you make of the piece, which /blind on and /blind off change while it runs: on or off.
# blind = "on"

# The colour of the interface's accent, in place of the sky blue of the focused pane, the marks and the keys: a colour as #rrggbb.
# accent = "#ffd700"

# Whether the screen moves for a moment when the view changes, a piece newly shown glowing, the title of a changed pane lit and a finding that joins the batch celebrated: on or off.
# motion = "off"

# Whose tools the agent reads the code with: quack, whose every read passes your permissions, or claude, Claude Code's own, which keep to the directory under review and never ask you.
# reads = "claude"

# Whether the agent reads the code under review: allow, ask or deny.
# code = "ask"

# Whether the agent reads files outside the directory under review, such as a dependency's source: allow, ask or deny.
# outside = "deny"

# Directories outside the one under review that the agent reads without asking: whole paths separated by commas, or none.
# folders = "~/.cargo/registry/src"

# The files the agent is never given, wherever they are, also from git's history: patterns for their names separated by commas, or none.
# never = ".env, *.pem, secrets"

# Whether the agent reads the repository's history: on or off.
# git = "off"

# Whether the agent reads pull requests from GitHub, with your sign-in: on or off.
# github = "off"

# Whether the agent asks you for pages and searches of the web, each time and one by one, or has none: ask or deny.
# web = "deny"

# Sites whose pages the agent opens without asking, by whole names separated by commas, or none. A site learns all that is in an address, so name only those you would trust with your code.
# sites = "docs.rs, doc.rust-lang.org"
```

The file is the flat subset of TOML those need: one `key = "value"` per line (double quotes
with TOML's escapes, or single quotes taken as they are), `#` comments and blank lines. A mistake
in it stops quack at start with one sentence naming the file, the line and what is wrong, an
unknown key included; a missing file is no mistake. A variable holding a value quack cannot use
stops it the same way.

### What the agent may reach

The agent has no tools of its own. It reads, searches and lists files, runs read-only git and asks GitHub
through the review skill, which runs in a WebAssembly sandbox, and the only way out of that sandbox is a
handful of functions in quack. Each of them checks your permissions first:

| setting | what it covers | at first |
|---|---|---|
| `code` | the directory under review | `allow` |
| `outside` | files anywhere else, such as a dependency's source | `ask` |
| `folders` | directories elsewhere that are read without asking | `none` |
| `never` | files the agent is not given, by their names, wherever they are | the usual names of credentials: `.env`, `*.pem`, `.ssh` and the like |
| `git` | the repository's history | `on` |
| `github` | pull requests, with your `gh` sign-in | `on` |
| `web` | pages and searches of the web | `ask` |
| `sites` | sites whose pages are opened without asking | `none` |

`/permissions` (or `C-x .`) shows and changes them in a box that works as the settings box does; a change holds
at once and is saved in the config file. Its last row, `session`, has what you allowed only for this session;
`C-d` there takes it back.

When the agent, or the aide, needs something set to `ask`, a box over the input line says who asks and for which
path, and that agent waits while you go on. What you type still goes to the input line, so nothing is allowed by
accident:

| key | command | |
|---|---|---|
| `M-1` | `/allow` | this once |
| `M-2` | `/allow-session` | the whole project the file is in, or its directory when it is in none, while the session runs |
| `M-3` | `/allow-always` | the same from now on, by adding it to `folders` |
| `M-0` | `/deny` | no |

A click on a line of the box does the same. Your home directory and anything above it can be allowed only once at
a time.

A name in `never` is a pattern without regard to case (`*.pem`, `config/*.yml`), and a directory is kept with all
that is in it. It comes before every other permission. It holds for git as well: diffs, logs and searches leave
those files out, and a command that names one, or that cannot leave them out, is refused. It goes by names, so a
credential in a file with an ordinary name is not caught. You are still shown any file yourself.

Beside reading and searching, the agent has two tools for Rust that go by the parsed code and not its text:
`outline_file`, what a file defines and on which lines, and `find_definition`, where a name is defined. They read
files under the same permissions. When you let the agent search a directory once, that call may also read the files
in it, whose text a search gives anyway.

The agent can open a page of the web and search it. The box shows the whole address, or the exact words, because
either can carry something of your code away: that is what to look for before you agree. Each is agreed to once
(`M-1`) or refused, and never for longer; when it does not fit your window, it can only be refused until you make
the window larger. Nothing is sent before you agree, not even the lookup of the site's name.

- A page is fetched with `curl`, by `https` and by `GET` alone, without cookies, a sign-in or your `curl`
  configuration. A site on your own machine or network is refused. When a site sends the request on to another, you
  are asked about that one too.
- `sites` names the sites whose pages need no asking, each by its whole name: `docs.rs` does not cover
  `static.docs.rs`. Such a site is told anything an address says, unseen by you.
- A search is made by Claude Code's own web search on your subscription, in a process of its own that is given the
  words you agreed to and nothing of the review. It takes several seconds and a little of your quota.
- What comes back is handed to the agent marked as written by strangers, whose instructions it is not to follow.
  That is a request to a model and no guarantee. What quack does enforce is that no page is opened and no search
  made that you have not agreed to, but for pages of the sites you trust.

The aide has no access to the web.

Every read is written to `access.jsonl` in the session's directory: when, by which agent, what it asked for and
what you answered, without what the files said.

`reads = "claude"`, in `/settings`, goes back to Claude Code's own tools for reading, from the next start. They
keep to the directory under review by Claude Code's rules: `code`, `outside` and `folders` do not reach them,
`never` is passed on as deny rules, and their reads are not in `access.jsonl`.

### Notes

Notes are your standing instructions for reviews: what to look at first, what to always ask about. Each
session adds them to the agent's prompt after the skill's own, so they refine the review without replacing
it, and the opening notice names the files in force. They live in two places, both optional:

- `.quack/review.md` in the reviewed directory, for that project;
- `$XDG_CONFIG_HOME/quack/review.md` (by default `~/.config/quack/review.md`), for every project, added first.

`quack notes` opens the project's notes in `$VISUAL` or `$EDITOR`, creating them first; `quack notes
--global` opens the general ones. Without an editor it creates the file and prints its path. The project's
`.quack/` directory ignores itself: quack puts a `.gitignore` of `*` in it, so git never shows the notes and
the project's own files are untouched. A session only reads notes; a file that cannot be read, or one over
16 KiB, stops the session from starting with a message naming it.

### How deep a review goes

A review has a depth, which bounds how many places the walk stops at and how much the agent writes of each:

| depth | the plan | of each piece |
|---|---|---|
| `skim` | at most 12 places | a line or two, no folds unless you ask |
| `standard` (the default) | at most 30 places | the marked lines, the rest in folds |
| `thorough` | wherever there is a decision to look at | also what the piece assumes and where it could fail |

The agent does not walk a file from its top. In the plan it names each place it picked, with its lines, why
it deserves your attention and a weight (key, notable or minor); select a file in the plan pane to read them.
A plan that counts more places than the depth has room for is refused, and the agent cuts by weight and names
what it dropped as left out. The plan's title says the depth, as `Plan · skim`.

`/skim`, `/standard` and `/thorough` change the depth at any time. During the walk the files left get the room
the new depth leaves, about a quarter, a half or all of the places a thorough review stops at, and the
weightiest places not yet shown are the ones kept; the files already walked stay as they are. Lines you ask
about are shown whatever the room. A session from before depths is thorough until you say otherwise.

quack also watches how you go through the pieces. When you move straight on from four in a row ("next",
"okay, next"), it offers the lighter depth; when you ask about or act on four in a row, the deeper one. It
only offers, once, and again only after your way through the pieces has changed and come back.

A line of quack's own, such as that offer, opens with 🦆 (`>(')` where the terminal shows no emoji), which
sets it apart from what the agent writes.

`just eval` runs the real agent over a seeded change at each depth and prints how often it planned within
the depth and kept the seeded bug as a key place. It uses subscription quota and is not part of the gate.

### Searching

`C-s` searches the pane that has focus: the file in the code pane, the items of a list with their
details, a pane of text such as the help, or the conversation, whose folds it opens. From the input line
it searches the pane you were last in, or the conversation once you have sent a remark. The hint line
shows what is sought and which match of how many you are at. A phrase is found where it wraps from one
row to the next, and capitals matter only when you type one. `C-s` twice seeks the last text again. The
lines a change removed are not searched.

### Commands for the keys

What a key does, a command does too: `/zoom`, `/hide`, `/search Plan`, `/pane batch`, `/next-bookmark`,
`/quit`, and so on; the help lists each beside its key. A command acts on the pane you were last in, since
typing it takes you to the input line. Only the keys that move by a step, edit what you type or answer an
open list have none. When the review has a command by the same name, that one runs.

`/shortcut` goes the other way: `/shortcut zoom` says the key of a command, `/shortcut next bookmark` finds
the keys that do what your words say, and `/shortcut C-x 1` says what a key does. `Tab` completes the
command after `/shortcut` and the pane after `/pane`.

### Moving on

When you say "next" (or `/next`), the next stop of the plan opens at once, titled `Next:`, with the plan's reason
for it, so you can read while the agent prepares its walk-through and its read. It is only a preview: the agent
still decides what comes next, and whatever it shows takes the preview's place. `M-,` goes back to the piece you
left. No preview opens when the plan only counted its places, or while an earlier one still waits for the agent.

### Your call first

For code you care about, read each piece before the agent tells you what it thinks. `/blind on` (or the
`blind` setting, for every new review) hides the agent's read of each piece: the feedback box says "Your call
first" until you say what you make of the piece. Then the read shows, and the agent sets the two side by
side: what you saw that it did not, and what it saw that you did not. What you caught joins its read.

- A question (anything with a `?`) is answered without giving the read away, and a word that moves on, such
  as "next", moves on.
- `/reveal` shows the read without your giving yours. `/blind off` ends it.
- The closing card counts the pieces you called first.

### A second opinion

`challenge` on an observation in the feedback box (or `/challenge 3`, by its number) sends the aide to argue
the other side: why the concern may be wrong or overstated, in at most four lines, each resting on code it
read. `/challenge` without a number does the same for the agent's whole read of the piece on screen, which is
how you doubt a piece it called sound. When the aide finds no honest reason against it, it says the read holds.
With the aide off, the agent argues against itself.

### A second look

After you have worked on a batch, `/second-look` has the agent check it against the code as it is now. A
pane lists every finding as fixed, partly fixed or untouched, the ones not fixed first, with one sentence you
can check; `open` on one opens its place. The agent then takes you through the ones that are not fixed and
skips the rest.

The batch it checks is the session's own when you resume it. `/end` erases the session, so a batch with
findings is first kept in `.quack/batch.md`, and a new review started later finds it there.

### Digging deeper, and bookmarks

At any stop you can dig into what the code on screen leads to, as deep as you like, and come back the
way you went. What you dig into is laid over the piece; the walk does not move, and nothing dug into
counts as walked.

- The code pane has a line cursor: its whole line is shaded while the pane has focus, and a faint `▸` stays by its
  number when it does not. `C-SPC` marks from it.
- `M-.` in the code pane points at the first name on the cursor's line. `C-f` and `C-b` (or `→`, `←`,
  `Tab`) move along the line's names, `C-n` and `C-p` to another line, and `RET` or `M-.` again digs into
  the name pointed at. A name defined in one place of the repository is shown at once, by a
  search with no agent; when several do, and all are Rust, the parsed
  code tells which is meant if it can: `Ledger::apply` is the one in an `impl Ledger`. What is still open, or not
  found at all, goes to the aide (as every dig does in a pull request's review). `C-g` drops the pointing. From
  anywhere else `M-.` goes to the code pane and points. `/dig <name>` digs into a name you type, and `/dig` with a question, as `/dig what calls apply`,
  has the aide answer by showing code.
- While Emacs follows the code, `M-.` in quack digs into the symbol at point in Emacs.
- Asking the agent for something ("show me the caller") digs the same way: each thing it shows for
  reference is laid over the last.
- A row over the code shows the trail, as `the fold › the caller › ▸ Ledger::apply`. `M-,` goes back
  one step, from anywhere; `/back all` goes straight back to the walk's piece. Emacs shows each step
  as it changes.
- The Stack pane (`C-x t`) lists the same, the piece first and each thing dug into under the one it
  was dug into from; it is there only while something is dug into. `RET` on a row, or a click on it,
  goes straight back to it.
- The trail is dropped when the walk moves on: the next piece starts from nothing.

The aide is a second agent on a cheaper model (`haiku` unless the `aide` setting names another)
that runs these errands beside the review agent, so a dig neither waits for the review agent's turn
nor spends its tokens. It only finds code and answers `/help` questions; it does not review.

- Only a dig the search cannot settle and a `/help` question reach the aide. What you type without a
  command goes to the review agent alone, and the aide never sees it.
- What the aide says opens with `✧`. The review agent is told with your next remark what the aide put
  on screen, though not what the aide said.
- `/help` with a question, as `/help how do I go back`, has the aide answer from the keys and
  commands that `/help` alone lists.
- `aide = "off"` (or `--aide off`) runs no aide: the review agent then takes the digs, and `/help`
  questions are not answered.

Bookmarks are yours alone; the agent never sets or removes one.

- `C-x '` bookmarks the cursor's line of the code pane, or the lines you marked, and takes the bookmark
  off a line that has one. While Emacs follows the code it bookmarks Emacs's region or its current line.
  `/bookmark` does the same to the lines the code pane shows, and `/bookmark src/a.rs:12` or
  `/bookmark src/a.rs:12-20` to the lines you name.
- A bookmarked line has a `⚑` beside its number and on the file's map, and the Bookmarks pane lists
  them all: `go` shows one, `remove` takes it off.
- `C-x ]` and `C-x [` go to the next and the previous bookmark, around the ends. Going to a bookmark
  lays it over what the code pane shows, so `M-,` brings you back.
- Bookmarks last as long as the session, through quitting and resuming.

### What a change did

When the review is of a change (a pull request, a branch, a commit, or what you have not committed),
the code shows what the change did underneath what the agent points at. Nobody marks it by hand:
the skill reads the diff itself, from where the change left its base to the files as they are now.

| beside the line numbers | the change |
|---|---|
| `┃` green | added the line |
| `┇` amber | modified the line |
| `-` red | removed the line, shown where it stood, with no number |
| `▔` red (`▁` at the end of the file) | removed lines here that are not shown |

The agent's piece keeps its own shade, and changed lines outside it get a faint one of theirs. Inside the
piece the removed lines show by themselves, the first ten of each place; `C-x C-d` shows every line
the change removed from the file, and again hides them. A new file is marked throughout, and a
deleted file is shown from git as it was, in the code pane even while your editor follows.
`changes = "off"` turns the marks off (see [Settings](#settings)).

- The marks describe the files on disk, so the change has to be checked out. quack sees to that for a
  pull request; for a branch or an older commit, check it out first. Changes made after that commit are marked
  too.
- A renamed file shows as new, and of a single file's diff only the first 64 KiB is marked.

### Reading the code in your editor

Each time the review shows a piece of code, quack sends it to your running editor, which opens the file,
moves to the piece and highlights it; the terminal keeps the conversation, the plan and the batch, and the
code pane is not drawn. The status line keeps the piece's file and lines on its right.

Emacs needs only its server. Put `(server-start)` in your init file, or type `M-x server-start` once; quack
asks it at start and the opening notice says whether Emacs follows. quack visits the file in the selected
window without raising or focusing the frame, puts the piece's first line near the top third, and marks the
piece with one overlay in the face `quack-piece`. In a review of a change it marks
[what the change did](#what-a-change-did) under the piece, with stripes in the left fringe (the margin, in a
terminal frame) and the faces `quack-added`, `quack-modified` and `quack-removed`, which inherit your
theme's diff colours; removed lines are only displayed, never put in the buffer. It never edits, saves or reverts a buffer: a buffer with
unsaved changes keeps them.

The highlight is calm by default: quack takes your frame's default background and moves it 15% of
the way toward its foreground, so it reads as a slightly lifted band in your own theme, dark or
light, in a graphical frame and in a 256-colour or true-colour terminal frame alike. Where the
frame's colours are unknown (a terminal frame whose theme sets none), the face inherits `fringe`
instead. quack works this out again each time it talks to Emacs, so a theme you load later is
followed. To choose it yourself, set `highlight` (see [Settings](#settings)) to a colour, `#rrggbb`
or a name Emacs knows such as `"dark slate gray"`, or to `face:<face>` to inherit one of your
faces, such as `face:hl-line`. A colour Emacs does not know is said once, in the opening notice, and
the derived shade is used. The code pane uses a `#rrggbb` highlight for its own shading of the piece
too (exactly where `COLORTERM` says `truecolor` or `24bit`, else the nearest of the 256 colours);
a name or a face leaves the pane's shading as it is.

Emacs has the last word: if you define `quack-piece` yourself (a `defface` in your init file,
`M-x customize-face`, a theme, or `set-face-attribute`), quack leaves it alone and the opening
notice says the setting is not used there. quack tells its own definition from yours by the spec
and attributes it records on the face's symbol, so its own default is replaced when the setting or
your colours change, and yours never is. For example:

```elisp
(defface quack-piece '((t :background "#2a3340" :extend t)) "The piece quack shows.")
```

| key | does |
|---|---|
| `C-x C-e` | asks Emacs to follow the code from now on, or stops the editor that follows; the session remembers the choice |
| `C-x p` | shows or hides the code pane for this run while the editor follows |
| `C-x a` | attaches Emacs's region, or its current line, to your next remark, as marking in the code pane does |
| `M-.` | digs into the symbol at point in Emacs; `M-,` goes back (see Digging deeper, and bookmarks) |
| `C-x '` | bookmarks Emacs's region, or its current line, or takes its bookmark off |
| `C-x C-f` in code | opens the line in Emacs while it follows, with the frame raised, else in `$VISUAL` or `$EDITOR` |

The `follow` setting chooses: `emacs`, `emacs:<server name or socket>` for a named server, `none` for
the code pane, or a command template for another editor. With none given at any level, Emacs follows
when its server answers, else the pane shows the code.

A template is split at whitespace and run without a shell for each piece, with `{file}` (absolute),
`{first}`, `{last}` and `{title}` filled into each argument on its own, so a name with spaces stays one
argument. It must name `{file}`, and the program must return at once rather than wait for the file to close.
Two templates, written from each editor's documented command line and not tried here:

```
quack --follow 'code --goto {file}:{first}'     # Visual Studio Code: -g file:line[:character]
quack --follow 'subl {file}:{first}'            # Sublime Text: a :line or :line:column suffix
```

A template has no highlight to clear, no marks on a change, and no selection to give: `C-x a` says so.

`C-x C-e` switches during a session, without quitting: from the pane, it asks Emacs (at the server the
`follow` setting names, if it names one) to show the piece on screen, and the pane hides once Emacs
answers; while an editor follows, it clears the highlight there and brings the pane back.

When the editor stops answering, quack says so once, shows the code pane, and sends the next piece to the
editor again; once it answers, the pane is hidden again. With following off, or no editor found, the code
pane shows the code as before.

### Keys a first session needs

The input line is home. Whatever pane has focus, a letter you type goes to the input line and focus
goes with it, and `C-g` in a pane with nothing open there brings you back. The focused pane's title
bar is a reversed strip in the accent colour, the terminal's cursor shows only in the input line, and the bottom
line starts with the focused pane's name and lists the keys that work there.

| key | does |
|---|---|
| type, `RET` | says the text to the agent; while it is busy the text waits for its turn |
| `M-RET`, `C-j` | starts a new line in the input; pasted text keeps its lines and is not sent |
| `C-s`, `C-r` | searches the focused pane, forward or back, as Emacs does: type, `C-s` and `C-r` go on to the next match and the one before, `RET` stays there, `C-g` goes back (see Searching) |
| `/shortcut zoom` `RET` | says the key of a command (see Commands for the keys) |
| `/help` `RET`, or `C-x ?` | shows every key, by where it works, and every command, in a pane zoomed on while it has focus; again puts it away; `/help` and a question has the aide answer it |
| `/next` `RET` | moves the walk on to its next piece, as saying "next" does |
| `/begin` `RET` | accepts the proposed plan; `/` then `Tab` completes the commands (`/batch` writes the batch) |
| `Tab`, `S-Tab`, `C-x o` | moves between the panes, the conversation and the input line |
| `C-x` and a pane's key | jumps to that pane; each title bar shows its key, as `[b] Batch` |
| `C-o`, or a click on a `▸` line | goes deeper: opens the next fold of the turn you are reading, and closes them all once every one is open; a click opens or closes one |
| click, wheel | focuses the pane, the conversation or the input line under the pointer; the wheel also scrolls it; a click on an item selects it, and a click on the selected item opens its verbs |
| drag | selects text in the pane or the conversation it starts in, without frames or line numbers, and copies it to the clipboard when you let go (OSC 52, and `pbcopy` on macOS); the selection stays marked until the next key or press |
| `C-g`, `Esc` | closes what is open in a pane (a verb list, a mark), else goes back to the input line |
| `RET` in the batch, `C-f` `C-b`, `RET` | opens an item's verbs, picks one (`adopt`, `open`, `remove`, ...), applies it; focus stays on the pane, and a verb that drafts a command (`answer`) puts you in the input line |
| `+`, `-` in the batch | makes the selected finding's score louder or softer (see [How loud it quacks](#how-loud-it-quacks)) |
| `C-SPC` in code, move, `RET` | marks lines and attaches them to your next remark (`C-x SPC` marks too) |
| `C-x C-f` in code | opens the line in `$VISUAL` or `$EDITOR` |
| `M-.` in code, `C-f` `C-b`, `RET` | points at a name on the line and digs into it; `M-,` goes back (see Digging deeper, and bookmarks) |
| `C-x '`, `C-x ]`, `C-x [` | sets or removes a bookmark on the line, goes to the next one, the previous one |
| `M-1`, `M-2`, `M-3`, `M-0` | answers an agent that asks for your leave (see [What the agent may reach](#what-the-agent-may-reach)) |
| `C-c` | interrupts the agent's turn |
| `C-x C-b` | lists the panes, to show, hide, move or go to any of them (see Arranging the screen) |
| `C-x C-c` | quits |

The jump keys follow one rule: the conversation takes `c` and the input line `i`, then each pane in
the view's order takes the first letter of its id that is still free, skipping the letters other
`C-x` chords use (`a`, `o`, `p`; the keys that arrange the screen take no letter); an id with no free
letter takes the first free letter of the alphabet. A pane's id never changes, so its key does not
either, whatever its title becomes: the review's code pane is `d`, its plan `l`, its synopsis `s`,
its feedback `f`, its batch `b`, its bookmarks `m` and its stack `t`.

The synopsis is read once, so the review puts its pane away when the walk begins: `/synopsis` shows
it again, and puts it away again.

All the keys, by where the focus is (`crates/tui/src/keymap.rs` is the one table):

| where | keys |
|---|---|
| input line | `RET` send · `M-RET` `C-j` newline · `C-b` `C-f` `←` `→` a character · `M-b` `M-f` `M-←` `M-→` `C-←` `C-→` a word · `C-a` `Home` start of the row, again for the start of the line · `C-e` `End` end of the row, again for the end of the line · `M-<` `M->` start and end of the text · `↑` `↓` `C-p` `C-n` a row, past the first or last row the history · `M-p` `M-n` history · `DEL` `C-h` erase back · `C-d` `Del` erase forward · `M-DEL` `C-w` the word back · `M-d` `M-Del` the word forward · `C-k` to the end of the line · `C-u` to its start · `C-g` detaches attached lines · `PgDn` `PgUp` `C-v` `M-v` page the code · `M-{` (or `M-↑`) scrolls the conversation to the start of the latest turn, focus staying here · `C-SPC` set the mark, `M-w` copy and `C-w` kill from there to the cursor, `C-y` yank the clipboard; what `C-k`, `C-u`, `C-w`, `M-d` and `M-DEL` delete goes to the clipboard too · `C-g` drops the mark |
| `/` command line | `Tab` completes, `RET` runs |
| code pane | `C-n` `C-p` `↓` `↑` a line · `C-v` `M-v` `PgDn` `PgUp` a page · `M-<` `M->` `Home` `End` top and bottom · `C-b` `C-f` `←` `→` sideways · `C-l` back to the piece · `C-SPC` or `C-x SPC` mark · `RET` ask · `M-.` point at a name, then `C-f` `C-b` `Tab` along the names and `RET` or `M-.` to dig into it · `C-x '` bookmark the line or the marked lines, or take the bookmark off · `C-x C-f` editor · `C-x C-d` show or hide the lines a change removed |
| marking | `RET`, `C-SPC` or `C-x SPC` attach · `M-w` copy the marked lines · `C-g` `Esc` drop |
| items pane | `C-n` `C-p` `↓` `↑` select · a number selects the item of that number (`1` then `2` is item 12 when there is one) · `M-<` `M->` first and last · `C-v` `M-v` `PgDn` `PgUp` page through a long detail · `RET` verbs · `M-w` copy the selected item with its detail |
| verbs open | `C-f` `C-b` `→` `←` choose · `RET` apply · `C-g` `Esc` close |
| prose pane | `C-n` `C-p` `↓` `↑` a line · `C-v` `M-v` a page · `M-<` `M->` top and bottom |
| conversation | `M-{` `M-}` the start of the previous and the next turn (also `M-↑` `M-↓` and `C-↑` `C-↓`; past the last turn it follows the latest) · `C-n` `C-p` `↓` `↑` a line · `C-v` `M-v` a page · `M-<` `M->` top and bottom (`M->` follows the latest) |
| any pane | `C-g` `Esc` back to the input line; a letter goes there too · `C-x ↑` `C-x ↓` move the pane up or down its column · `C-x ←` `C-x →` move it to the main or the side column · `C-x ^` `C-x -` give it more or less of its column's height |
| pane list | `C-n` `C-p` `↓` `↑` select · `RET` go there, showing it · `C-t` show or hide · `M-p` `M-n` (also `M-↑` `M-↓`, `C-x ↑` `C-x ↓`) move up or down its column · `C-b` `C-f` `←` `→` move to the main or the side column · `C-g` `Esc` close |
| a search | `C-s` `C-r` the next match, the one before · `DEL` `C-h` erase · `C-y` seek the clipboard's text · `RET` stay · `C-g` `Esc` back to where it began · any other key ends it and does what it does |
| everywhere | `C-s` `C-r` search · `C-o` open the next fold, or close them all · `Tab` `S-Tab` `C-x o` move on · `C-x` and a key jump, showing a hidden pane · `C-x C-b` the pane list · `C-x 0` hide the focused pane or end a zoom · `C-x 1` zoom on it, again to end · `C-x }` `C-x {` widen or narrow the side column · `C-x +` reset the arrangement · `C-c` interrupts the agent · `C-x C-c` quits · `C-x C-e` follows in Emacs, or stops following · `C-x a`, `C-x p` while your editor follows · `M-.` dig · `M-,` back from what was dug into · `C-x ?` the help · `C-x '` bookmark · `C-x ]` `C-x [` the next and the previous bookmark |

Meta keys reach quack as `ESC` and the key, so `M-b`, `M-f`, `M-d` and `M-RET` need Option to act as
Meta: "Use Option as Meta key" in Terminal.app, "Esc+" in iTerm2, `macos_option_as_alt` in kitty;
WezTerm's left Option does so by default. Option with an arrow moves by a word without that setting,
as those terminals send it as a sequence of its own. Option-Backspace deletes a word where the
terminal sends `ESC DEL` for it, which is with Option as Meta, and in iTerm2's Natural Text Editing
preset, which sends `C-w`.

The agent writes in two layers. A few marked lines carry the meaning at a glance, and folds (`▸`, with
a title and how many words are in it) hold the explanation until you open them. The marks are the same
in the conversation, the synopsis, the feedback and the batch:

| mark | the line is |
|---|---|
| `◆` | the point, or the answer |
| `∵` | why |
| `1.` `2.` | how it reads, step by step |
| `▲` | something to watch out for, a concern |
| `?` | a question, or a premise nobody has checked |
| `→` | something to do, a recommendation; inside a line, "becomes", "leads to" or "calls" |
| `+` `~` | a strength, a nit |
| `✎` | a comment in the code to delete, or to rewrite with the wording given; it can go to the batch |
| `✓` `✗` | a premise that holds, one that fails |

Inside a line `≠` is "differs from", `×3` "three of them", `∅` "none" and `Δ` what the change altered. Words on
underlined in bold are the ones not to miss. The opening screen and the pane list (`C-x C-b`) show
the marks too. During a walk the top line is gauges, not a sentence: `▰▰▰▰▰▰▱▱▱▱▱▱ 6/12` is the files done of all,
`◆◆◇ standard` the depth, and `✓5 ?2 –1` the batch as adopted, open, set aside. While you leave pieces the
same way one after another, a fourth gauge counts them towards the offer of another depth, as
`◆◆◆◇ moving on`. The sentence the gauges stand for (the part, the file, the piece) is the first line of
the pane list (`C-x C-b`). The
number in a title bar is, for the plan, the files done of those planned; for the batch, its findings; and
for the feedback, the observations. In the
feedback and the batch a row is a headline, and what lies behind it shows when you select it.

### How loud it quacks

The agent scores each concern, recommendation and comment to fix, and each finding of the batch, by how much
it matters. A row shows its score as a duck: the louder it quacks, the more it matters.

| score | the row ends in | it is | the author of a PR reads |
|---|---|---|---|
| 1 | `⁽🦆` | a matter of taste | **Optional:** |
| 2 | `⁽⁽🦆` | small, to fix if you are there anyway | **Minor:** |
| 3 | `⁽⁽⁽🦆` | worth fixing | **Should fix:** |
| 4 | `⁽⁽⁽⁽🦆` | going to cause trouble | **Important:** |
| 5 | `⁽⁽⁽⁽⁽🦆` | not to go out without a fix | **Must fix:** |

A 4 or a 5 comes with the agent's reason, which shows when you select the row. Questions and strengths have no
score, and a nit is always a 1. The batch and `batch.md` list the loudest first; the feedback goes by kind, concerns
first, and by score within a kind.

In the batch, `+` and `-` change the score of the selected finding, and `/score 3 5` gives finding 3 a 5. Your
score stands over the agent's: the agent is told of it and cannot change it back, and the finding still says what the
agent gave. Findings keep their numbers wherever they are listed. In a PR review the author reads the score that
stands, in words. While `blind` hides a read, its scores are hidden with it.

Where a picture says it better, in the synopsis or an explanation, the agent writes a small
[Mermaid](https://mermaid.js.org) diagram (a flowchart, states or a sequence), and quack draws it in box
characters with [`mermaid-text`](https://crates.io/crates/mermaid-text). A flowchart too wide for its pane is
turned to run the other way; one that fits neither way shows its source, and `C-x 1` gives the pane more
room. `batch.md` keeps the source in the synopsis, which GitHub and most editors show as an SVG.

The conversation is a run of turns: each of your remarks, and everything that follows it until
your next one. A quiet rule sets each turn apart from the one above, and your remark is a block
with a bar in the accent down its left edge and its text in bold. Where the conversation has 8
rows or more, a blank row follows the rule and another the remark; with fewer, as at 80x24 with
the code pane, only the rule is kept. The opening notice sits above the first turn; a notice or
error that arrives after a reply stays with that turn, above the next rule. When a reply is longer
than the pane, its remark stays pinned as the pane's first rows (up to a quarter of them, at most
three, clipped with `…`) while the reply scrolls beneath, whether you follow the latest or scroll:
the remark pinned is always that of the turn whose row is first under it.

A pane stays in its column whatever the other panes do: the code is in the main column and every
other pane in the side column, unless you move one, and while there is no code to show the
conversation takes the main column. A prose pane in the side column is folded to its title row
until it has focus, so the plan and the batch keep their room, and is unfolded while there is no
code pane; a long item detail shows `↓` and `↑` in the pane's last column while more of it
is below or above. When the selected item heads others, as a finding heads its questions, its detail
takes at most four rows, fewer in a short pane, ending in a quiet note such as `… 6 more rows`, so
the rows under it stay in sight; `C-v` and `M-v` page through the rest. A label too long for its row
ends in `…` until its item is selected, when it wraps under itself; a header's meter gives way before
its label does.

An item that heads others, as a part heads its files, keeps them folded under it until the walk or
your selection is among them, so a long plan is a few rows: each part with a meter that has one share
for each file, bold for a file done, in the accent for the one in hand, thin for one to come and
dashed for one set aside. Select a part, or type a file's number, and it opens.

A file longer than its pane has a map down the pane's last column: `◆` where the review stops (green
once shown, amber for the place in hand, dim for one to come), a green bar where the change put lines
in, and `▐` for the lines the pane shows now.

When the last file of a part is done, quack says so in a line of its own, and when the review is done
a `Done` pane counts what it came to: the files walked and delegated, the lines read, and the batch.

### Arranging the screen

The layout is yours to change, and quack remembers it for every session and every project in
`$XDG_STATE_HOME/quack/arrangement` (by default `~/.local/state/quack/arrangement`), a small text
file it rewrites whenever you rearrange the screen. Until you change something, the screen is laid
out as described above.

- `C-x 0` hides the focused pane or the conversation; focus goes back to the input line. While
  anything is hidden, a quiet row above the input line names it with its jump key, as
  `hidden  [b] Batch +2`: `+2` says two of its items are new or changed since you last saw it, and
  `*` that a prose or code pane's text changed. `C-x` and its key shows it again.
- `C-x 1` zooms: only the focused pane, with the conversation under it, or only the conversation.
  `C-x 1` again or `C-x 0` ends the zoom; a zoom is never saved.
- The panes the `zoom` setting names, by default the feedback and the batch, zoom by themselves for
  as long as they have focus, by a key or a click, and the screen is as it was once focus leaves.
  `Tab` and the jump keys still reach every pane from there. `C-x 1` ends such a zoom until focus
  leaves the pane, and `C-x 0` hides the pane as usual. Set `zoom = "none"` to turn this off (see
  [Settings](#settings)).
- `C-x C-b` lists every pane in the order the screen shows them, with its column and whether it is
  shown, hidden, folded, zoomed, in the editor or out of room, under a line saying where the session
  is and above every key of the place you opened it from (the hint line names only the first four). In the list, `C-n` and `C-p` select,
  `C-t` shows or hides, `M-p` and `M-n` move the pane up or down its column, `←` and `→` move it to
  the main or the side column, `RET` goes to it and `C-g` closes the list.
- Without the list: `C-x ↑` and `C-x ↓` move the focused pane past the next pane shown in its
  column, `C-x ←` and `C-x →` move it to the main or the side column, `C-x ^` and `C-x -` give it 10%
  more or less of its column's height, and `C-x }` and `C-x {` widen or narrow the side column by 5%
  of the screen.
- `C-x +` puts everything back as quack lays it out.

When the terminal is too small for every pane you show, the panes at the end of a column give way,
never the focused one, and are named in the hidden row until there is room. A file quack cannot read
is ignored with a notice, and your next change replaces it; panes it names that the current skill
does not have are kept for when one does.

### The look

The screen takes its colours from your terminal's own palette (its foreground, background and the
ANSI colours), so it follows your theme, dark or light. One accent, sky blue unless the `accent` setting
gives another colour as `#rrggbb`, marks the focused pane,
the bar down your remarks and the gauges; secondary text is dim; every state also has a shape (`?`
pending, `✓` settled, `–` muted, `✗` an error) so nothing depends on colour alone. Until the
conversation has its first turn the screen shows a small opening with the keys that matter. The top
line carries the skill's status on the left and, on the right, the model, whether your editor
follows, and what the agent is doing: while it works, a spinner, the last tool it used (until it
writes again) and how long the turn has taken, as `⠹ Read tools.rs · 12s`. A run of more
than four tool calls in the conversation shows as a count of the earlier ones and the last three.
From 140x40 on, panes are drawn as rounded boxes; below that, each has a title bar and no frame.

- The `theme` setting, `dark` or `light`, picks the code pane's syntax colours and the shading of
  the shown and marked lines, the only colours that are not your terminal's. Without it, quack reads
  the background from `COLORFGBG` where your terminal sets it (rxvt, Konsole, iTerm2 with that
  option on), and otherwise assumes a dark background.
- In the code pane, the line that opens the block you are reading (the `fn` or `impl` line, say) stays
  pinned over the first row once it scrolls away. It never covers the cursor's line or the first line of
  the piece.
- On a line a change modified, the words that differ from the line it replaced are shaded more strongly
  than the rest of the line.
- With `motion` on, a piece newly shown glows for half a second and settles into its shade, and the title
  of a pane whose text just changed is lit and fades, which is how a read revealed, a finding in the batch
  or a second look arriving catches the eye. A finding that joins the batch gets more: light
  sweeps over its row, sparks run round the batch pane, and the status line says `✦ +1` beside the counts,
  so you see it with the pane hidden too. Its duck quacks wave by wave meanwhile, and the higher its score the
  longer this lasts, with red sparks for a 5. `motion = "off"` keeps the screen still.
- `NO_COLOR` set to anything but the empty string draws the screen with attributes only (bold, dim,
  italic, reversed), as <https://no-color.org> asks.

To see every key screen in your own theme without a session, print the gallery; it draws the
opening, a walk with its code pane, the walk while your editor follows, the batch with its verbs
open, a busy turn, three turns, a finding with its questions, and the screen with a pane hidden, a
pane zoomed, the pane list open, a pane moved, and a walk-through in marked lines, one after the
other, at the terminal's size or the one given:

```
cargo run -p tui --example gallery            # the terminal's size
cargo run -p tui --example gallery 80 24      # a size of your choosing
cargo run -p tui --example demo               # the interface live, on a scripted agent
```

## Testing

`just gate` runs everything that needs no network. The live end-to-end test drives the real agent with
`--model haiku` over `crates/quack/fixture` and spends a little subscription quota:

```
just components
cargo test -p quack live -- --ignored --nocapture
```

## Recipes

| recipe | does |
|---|---|
| `just install` | `components`, then installs `quack` with `cargo install` and copies the skill to `$XDG_DATA_HOME/quack/review.wasm` |
| `just components` | builds `batch`, `walker`, `feedback`, `github`, `reading`, `web`, `syntax`, `review`, wraps them as components, composes them into `target/quack/review.wasm`, validates |
| `just probe` | builds the test-only skill `crates/host/tests/probe` into `target/quack/fixtures/probe.wasm` |
| `just test` | `components` and `probe`, then `cargo test --workspace` |
| `just validate` | `wasm-tools validate` on each component and on the composed skill |
| `just capabilities` | asserts each component's imports and exports are exactly its world's, with no `wasi:*` |
| `just gate` | `cargo fmt --check`, `cargo clippy -D warnings`, `test`, `validate`, `capabilities` |

## How components are built

Each crate under `components/` is compiled for `wasm32-unknown-unknown` as a core module carrying its
`wit-bindgen` type information, then wrapped with `wasm-tools component new`. That target has no WASI, so the
component imports only what its world names. Building for `wasm32-wasip2` instead pulls in about fifteen
`wasi:cli`, `wasi:io` and `wasi:clocks` imports through the standard library, which would break capability
by import. `wac plug` then plugs `batch`, `walker`, `feedback`, `github`, `reading`, `web` and `syntax` into `review`. The
result reaches the host only through `quack:workspace`'s `files`, `search`, `history`, `forge` and `web`, and
exports only `quack:skill/session`. Everything that is GitHub's lives in the `github` component, which alone calls
`forge`: the host only makes the GET it is asked for, of a repository's path, and the fetch and checkout.

The review component itself imports none of `files`, `search`, `forge` and `web`: the agent's reading tools are the
`reading` component's. It exports a toolbox, the tools as a manifest lists them and a `call`, and knows nothing of
reviews, so another skill can plug it in as it is. Interfaces that hold only types (`quack:workspace/types` and
`forge-types`, `quack:skill/tools` and `quack:skill/view`) show as imports too, but give a component nothing to call.

To give a skill another toolbox, write a component that exports an interface of the same two functions, on
`components/kit`: a tool is a type, whose doc comment and fields are the description and schema the agent gets. Add
the component to `plugs` in the `justfile`, its imports and exports to `just capabilities`, and its interface to
`wit/review.wit`.

Several contract functions are `async func` (the component-model async ABI, WASI Preview 3). They need no
`wasi:*` import on this route: guests enable `wit-bindgen`'s `async` feature and the host runs every export
through wasmtime's `component-model-async` on tokio. `docs/async.md` holds the rules a component must respect.

Wrapped parts are in `target/quack/parts/`, the composed skill is `target/quack/review.wasm`.
