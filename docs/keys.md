# Keys

These pages write Emacs's keys, which are the default. `/help` lists the keys of the style in use, and [Vim's keys](#vims-keys) are below.

## Keys a first session needs

The input line is home. Whatever pane has focus, a letter you type goes to the input line and focus
goes with it, and `C-g` in a pane with nothing open there brings you back. The focused pane's title
bar is a reversed strip in the accent colour, the terminal's cursor shows only in the input line, and the bottom
line starts with the focused pane's name and lists the keys that work there.

| key | does |
|---|---|
| type, `RET` | says the text to the agent; while it is busy the text waits for its turn |
| `M-RET`, `C-j` | starts a new line in the input; pasted text keeps its lines and is not sent |
| `C-s`, `C-r` | searches the focused pane, forward or back, as Emacs does: type, `C-s` and `C-r` go on to the next match and the one before, `RET` stays there, `C-g` goes back (see [Searching](#searching)) |
| `/shortcut zoom` `RET` | says the key of a command (see [Commands for the keys](#commands-for-the-keys)) |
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
| `+`, `-` in the batch | makes the selected finding's score louder or softer (see [How loud it quacks](review.md#how-loud-it-quacks)) |
| `C-SPC` in code, move, `RET` | marks lines and attaches them to your next remark (`C-x SPC` marks too) |
| `C-x C-f` in code | opens the line in `$VISUAL` or `$EDITOR` |
| `M-.` in code, `C-f` `C-b`, `RET` | points at a name on the line and digs into it; `M-,` goes back (see [Digging deeper, and bookmarks](review.md#digging-deeper-and-bookmarks)) |
| `C-x '`, `C-x ]`, `C-x [` | sets or removes a bookmark on the line, goes to the next one, the previous one |
| `M-1`, `M-2`, `M-3`, `M-0` | answers an agent that asks for your leave (see [What the agent may reach](permissions.md)) |
| `C-c` | interrupts the agent's turn |
| `C-x C-b` | lists the panes, to show, hide, move or go to any of them (see [Arranging the screen](screen.md#arranging-the-screen)) |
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

## Vim's keys

`keys = "vim"` (or `--keys vim`, `QUACK_KEYS=vim`, or the `keys` row of `/settings`, which holds at once)
gives quack the keys a Vim user's hands know. Every key the screen names, in the hint line, `/help`,
`/shortcut` and what quack says, is then the Vim one. These pages write Emacs's keys; `/help` is the list
for the style in use.

- In a pane a character is a key, as in normal mode: `j` `k` move, `gg` and `G` go to the ends, `Ctrl-d`
  and `Ctrl-u` page, `/` and `?` search, and `n` and `N` go on to the next match and the one before.
- The input line types, as insert mode does, with a shell's editing keys (`Ctrl-w`, `Ctrl-u`, `Ctrl-a`,
  `Ctrl-e`). `Esc` leaves it for the pane you were last in, `i` or `a` comes back, and `:` comes back and
  starts a command, which is typed as `/name`.
- `Space` begins the rarer keys, as `C-x` does in Emacs's style: `Space` and a pane's letter jumps to it,
  and the second key is otherwise the one after `C-x`, a capital where Emacs's has Control: `Space Q`
  quits (`C-x C-c`), `Space B` lists the panes, `Space E` has your editor follow, `Space 1` zooms.
- `Ctrl-w` begins Vim's own window keys: `Ctrl-w w` and `Ctrl-w p` the next and the previous pane,
  `Ctrl-w o` zoom, `Ctrl-w c` hide, `Ctrl-w K` `J` `H` `L` move the pane, `Ctrl-w +` `-` `>` `<` `=` size.
- In the input line `Space` is typed, so the keys it begins need `Esc` first. `Tab` and `Shift-Tab` move
  between panes from anywhere, and `Ctrl-q` quits from anywhere.

| where | keys |
|---|---|
| code pane | `j` `k` a line · `Ctrl-d` `Ctrl-u` (or `Ctrl-f` `Ctrl-b`) a page · `gg` `G` top and bottom · `h` `l` sideways · `gp` back to the piece · `v` mark, then `Enter` attach, `y` copy, `Esc` drop · `Enter` ask about the line · `gd` point at a name, then `l` `h` (or `w` `b`) along the names and `Enter` to dig into it · `Ctrl-o` back from what was dug into · `m` bookmark · `Space F` open in your editor |
| items pane | `j` `k` select · a number selects that item · `gg` `G` first and last · `Ctrl-d` `Ctrl-u` page through a long detail · `Enter` verbs, then `l` `h` choose, `Enter` apply, `Esc` close · `y` copy · `+` `-` the score |
| prose pane, conversation | `j` `k` a line · `Ctrl-d` `Ctrl-u` a page · `gg` `G` top and bottom · `y` copy a prose pane · `{` `}` the turn before and after in the conversation |
| any pane | `i` `a` the input line · `:` a command · `/` `?` search, `n` `N` again · `Space` and a key · `Ctrl-w` and a key |
| a search | `Ctrl-g` `Ctrl-t` the next match and the one before while you type · `Enter` stay · `Esc` back to where it began |
| pane list (`Space B`) | `j` `k` select · `Enter` go · `t` show or hide · `K` `J` up and down its column · `H` `L` main or side column · `Esc` `q` close |
| settings box | the arrows, `Enter`, `Ctrl-d` for the default, `Esc` close |
| everywhere | `Tab` `Shift-Tab` move on · `Ctrl-q` quit · `Ctrl-c` interrupt the agent · `Ctrl-o` back · `Alt-.` dig into the name under the editor's cursor · `Alt-1` `Alt-2` `Alt-3` `Alt-0` answer an agent that asks |

Two things Vim has are not here: counts (a number in an items pane selects an item), and Vim's editing
inside the input line. Keys cannot be remapped one by one.

## Searching

`C-s` searches the pane that has focus: the file in the code pane, the items of a list with their
details, a pane of text such as the help, or the conversation, whose folds it opens. From the input line
it searches the pane you were last in, or the conversation once you have sent a remark. The hint line
shows what is sought and which match of how many you are at. A phrase is found where it wraps from one
row to the next, and capitals matter only when you type one. `C-s` twice seeks the last text again. The
lines a change removed are not searched.

## Commands for the keys

What a key does, a command does too: `/zoom`, `/hide`, `/search Plan`, `/pane batch`, `/next-bookmark`,
`/quit`, and so on; the help lists each beside its key. A command acts on the pane you were last in, since
typing it takes you to the input line. Only the keys that move by a step, edit what you type or answer an
open list have none. When the review has a command by the same name, that one runs.

`/shortcut` goes the other way: `/shortcut zoom` says the key of a command, `/shortcut next bookmark` finds
the keys that do what your words say, and `/shortcut C-x 1` says what a key does. `Tab` completes the
command after `/shortcut` and the pane after `/pane`.
