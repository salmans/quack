# Running a review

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
to `.quack/batch.md` in the reviewed directory, in place of an earlier one, for a [second look](review.md#a-second-look).

```
quack [review] [--skill <component>] [--kind <code|pr>] [<setting flags>] [<directory>]
quack resume [<session id>] [<setting flags>] [--accept-divergence]
quack list
quack notes [--global]
quack config
quack check [<session id>] [--accept-divergence]
```

- `quack` starts a new session over the directory, the current one by default. The setting flags are
  `--model`, `--follow`, `--theme` and one for each other setting (see [Settings](settings.md)); `--model` is passed to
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

## Notes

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
