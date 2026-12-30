# Settings

These settings stand from session to session: `model`, `follow`, `theme`, `highlight`, `zoom`,
`changes`, `depth`, `aide`, `blind`, `accent`, `motion`, `keys` and `reads`, and what the agent may reach, `code`,
`outside`, `folders`, `never`, `git`, `github`, `web` and `sites` (see
[What the agent may reach](permissions.md)). Each is taken from the first of these that gives it, most specific first:

1. the command-line flag, which is `--` and the setting's name, such as `--model`;
2. what is remembered with the session, on resume: the model and the follow choice are remembered
   whenever a flag gives them, and the follow choice also when `C-x C-e` changes it (the theme, the highlight, the zoom and the marks on changes belong to your
   terminal and your editor, not to the session, and the depth is said to a review once, when it
   starts, so they are not remembered);
3. the environment variable, which is `QUACK_` and the setting's name in capitals, such as
   `QUACK_MODEL` (one set to nothing counts as unset);
4. the config file, `$XDG_CONFIG_HOME/quack/config.toml` (by default `~/.config/quack/config.toml`);
5. quack's default: the agent's own model, Emacs when its server answers, the theme `COLORFGBG`
   suggests, a highlight derived from your editor's theme, a zoom on the feedback and the batch,
   marks on what a change altered, a standard review, an aide on `haiku`, the agent's read shown at
   once, the sky-blue accent, motion on, Emacs's keys, the code read with quack's tools, and an agent that reads the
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
does and the values it takes, and prints its path when the editor exits.

The file is the flat subset of TOML those need: one `key = "value"` per line (double quotes
with TOML's escapes, or single quotes taken as they are), `#` comments and blank lines. A mistake
in it stops quack at start with one sentence naming the file, the line and what is wrong, an
unknown key included; a missing file is no mistake. A variable holding a value quack cannot use
stops it the same way.
