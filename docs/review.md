# The review

What a review is made of, beyond saying "next": how deep it goes, how you leave a piece, your own read before the agent's, a second opinion and a second look, digging into the code, what a change did, and how much a finding matters.

## How deep a review goes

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

## Moving on

When you say "next" (or `/next`), the next stop of the plan opens at once, titled `Next:`, with the plan's reason
for it, so you can read while the agent prepares its walk-through and its read. It is only a preview: the agent
still decides what comes next, and whatever it shows takes the preview's place. `M-,` goes back to the piece you
left. No preview opens when the plan only counted its places, or while an earlier one still waits for the agent.

## Your call first

For code you care about, read each piece before the agent tells you what it thinks. `/blind on` (or the
`blind` setting, for every new review) hides the agent's read of each piece: the feedback box says "Your call
first" until you say what you make of the piece. Then the read shows, and the agent sets the two side by
side: what you saw that it did not, and what it saw that you did not. What you caught joins its read.

- A question (anything with a `?`) is answered without giving the read away, and a word that moves on, such
  as "next", moves on.
- `/reveal` shows the read without your giving yours. `/blind off` ends it.
- The closing card counts the pieces you called first.

## A second opinion

`challenge` on an observation in the feedback box (or `/challenge 3`, by its number) sends the aide to argue
the other side: why the concern may be wrong or overstated, in at most four lines, each resting on code it
read. `/challenge` without a number does the same for the agent's whole read of the piece on screen, which is
how you doubt a piece it called sound. When the aide finds no honest reason against it, it says the read holds.
With the aide off, the agent argues against itself.

## A second look

After you have worked on a batch, `/second-look` has the agent check it against the code as it is now. A
pane lists every finding as fixed, partly fixed or untouched, the ones not fixed first, with one sentence you
can check; `open` on one opens its place. The agent then takes you through the ones that are not fixed and
skips the rest.

`/batch` after a second look writes only what remains: the findings found fixed are left out of `batch.md`,
and quack says which, and each of the others says what the second look found still missing. Nothing leaves the
batch pane, and another `/second-look` that finds one not fixed after all brings it back.

The batch it checks is the session's own when you resume it. `/end` erases the session, so a batch with
findings is first kept in `.quack/batch.md`, and a new review started later finds it there. That new review
starts with an empty batch, so the agent gives each finding not fixed as a recommendation again, and `batch`
on the ones you still want puts them in the batch `/batch` writes.

## Digging deeper, and bookmarks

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

## What a change did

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
`changes = "off"` turns the marks off (see [Settings](settings.md)).

- The marks describe the files on disk, so the change has to be checked out. quack sees to that for a
  pull request; for a branch or an older commit, check it out first. Changes made after that commit are marked
  too.
- A renamed file shows as new, and of a single file's diff only the first 64 KiB is marked.

## How loud it quacks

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
