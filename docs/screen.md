# The screen

## What the agent writes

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

Where a picture says it better, in the synopsis or an explanation, the agent writes a small
[Mermaid](https://mermaid.js.org) diagram (a flowchart, states or a sequence), and quack draws it in box
characters with [`mermaid-text`](https://crates.io/crates/mermaid-text). A flowchart too wide for its pane is
turned to run the other way; one that fits neither way shows its source, and `C-x 1` gives the pane more
room. `batch.md` keeps the source in the synopsis, which GitHub and most editors show as an SVG.

## How the screen is laid out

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

## Arranging the screen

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
  [Settings](settings.md)).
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

## The look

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
