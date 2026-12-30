# Reading the code in your editor

Each time the review shows a piece of code, quack sends it to your running editor, which opens the file,
moves to the piece and highlights it; the terminal keeps the conversation, the plan and the batch, and the
code pane is not drawn. The status line keeps the piece's file and lines on its right.

Emacs needs only its server. Put `(server-start)` in your init file, or type `M-x server-start` once; quack
asks it at start and the opening notice says whether Emacs follows. quack visits the file in the selected
window without raising or focusing the frame, puts the piece's first line near the top third, and marks the
piece with one overlay in the face `quack-piece`. In a review of a change it marks
[what the change did](review.md#what-a-change-did) under the piece, with stripes in the left fringe (the margin, in a
terminal frame) and the faces `quack-added`, `quack-modified` and `quack-removed`, which inherit your
theme's diff colours; removed lines are only displayed, never put in the buffer. It never edits, saves or reverts a buffer: a buffer with
unsaved changes keeps them.

The highlight is calm by default: quack takes your frame's default background and moves it 15% of
the way toward its foreground, so it reads as a slightly lifted band in your own theme, dark or
light, in a graphical frame and in a 256-colour or true-colour terminal frame alike. Where the
frame's colours are unknown (a terminal frame whose theme sets none), the face inherits `fringe`
instead. quack works this out again each time it talks to Emacs, so a theme you load later is
followed. To choose it yourself, set `highlight` (see [Settings](settings.md)) to a colour, `#rrggbb`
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
| `C-x C-e` | asks your editor to follow the code from now on, or stops the editor that follows; the session remembers the choice |
| `C-x p` | shows or hides the code pane for this run while the editor follows |
| `C-x a` | attaches Emacs's region, or its current line, to your next remark, as marking in the code pane does |
| `M-.` | digs into the symbol at point in Emacs; `M-,` goes back (see [Digging deeper, and bookmarks](review.md#digging-deeper-and-bookmarks)) |
| `C-x '` | bookmarks Emacs's region, or its current line, or takes its bookmark off |
| `C-x C-f` in code | opens the line in Emacs while it follows, with the frame raised, else in `$VISUAL` or `$EDITOR` |

## Neovim

Neovim follows the code as Emacs does, and needs nothing set up: every Neovim listens on a socket of its
own, and quack talks to it with `nvim --server <address> --remote-expr`. With `follow = "nvim"` quack looks
for it in this order:

1. the Neovim whose terminal quack runs in (`:terminal`, where Neovim sets `$NVIM`);
2. a running Neovim that has a window on a screen, the one started last when there are several, found by
   the socket it opened under `$XDG_RUNTIME_DIR` or `$TMPDIR/nvim.<you>/`.

To name one yourself, set `follow = "nvim:<address>"` with what `:echo v:servername` shows there, or start
Neovim with `nvim --listen /tmp/quack.sock` and set `follow = "nvim:/tmp/quack.sock"`.

quack shows the piece in the window you are in. A terminal, a file tree or a floating window is never
taken: from a terminal inside Neovim the code goes to the window you were in before, or to another that
shows a file, or to a new window opened left of the terminal, and the terminal keeps the focus. The piece's
first line goes near the top third and its lines are highlighted with the group `QuackPiece`. In a review of
a change, added and modified lines get a sign and the groups `QuackAdded` and `QuackModified`, and removed
lines are drawn where they stood as lines that are not in the buffer, in `QuackRemoved`; the three link to
`DiffAdd`, `DiffChange` and `DiffDelete` until you define them. quack never edits or saves a buffer, and
leaves no function or autocommand behind: the Lua it runs is sent with each question
(`crates/quack/src/follow/neovim.lua` is all of it).

The highlight is derived as in Emacs, from `Normal`'s background moved 15% toward its foreground; where the
theme leaves the background to the terminal, or the terminal shows no true colour, `QuackPiece` links to
`CursorLine`. The `highlight` setting takes a colour, or `face:<group>` to link to a highlight group, such as
`face:Visual`. A `QuackPiece` you define yourself is kept, and the opening notice says so:

```lua
vim.api.nvim_set_hl(0, 'QuackPiece', { bg = '#2a3340' })
```

`vim.g.quack_piece` holds the file, first line, last line and title of the piece shown, for a statusline.

The keys of the table above do the same with Neovim: the selection attached or bookmarked is the lines
selected in visual mode, or the cursor's line, and from a terminal inside Neovim the last selection you
made in the code's window while the cursor is still in it; the name dug into is the word under the cursor.

The `follow` setting chooses: `emacs`, `emacs:<server name or socket>` for a named server, `nvim`,
`nvim:<address>`, `none` for the code pane, or a command template for another editor. With none given at
any level, Emacs follows when its server answers, else the pane shows the code, as before Neovim was
known: Neovim follows only when `follow` names it, or when you ask with `C-x C-e` (which, with no `follow`
set, asks Neovim if quack runs in a terminal inside it or `keys` is `vim`, else Emacs).

A template is split at whitespace and run without a shell for each piece, with `{file}` (absolute),
`{first}`, `{last}` and `{title}` filled into each argument on its own, so a name with spaces stays one
argument. It must name `{file}`, and the program must return at once rather than wait for the file to close.
Two templates, written from each editor's documented command line and not tried here:

```
quack --follow 'code --goto {file}:{first}'     # Visual Studio Code: -g file:line[:character]
quack --follow 'subl {file}:{first}'            # Sublime Text: a :line or :line:column suffix
```

A template has no highlight to clear, no marks on a change, and no selection to give: `C-x a` says so.

`C-x C-e` (or `/follow`) switches during a session, without quitting: from the pane, it asks your editor
(the Emacs or Neovim the `follow` setting names, if it names one) to show the piece on screen, and the pane
hides once the editor answers; while an editor follows, it clears the highlight there and brings the pane
back.

When the editor stops answering, quack says so once, shows the code pane, and sends the next piece to the
editor again; once it answers, the pane is hidden again. With following off, or no editor found, the code
pane shows the code as before.
