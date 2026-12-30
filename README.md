# quack

An interactive code review in the terminal. An AI agent (Claude Code, on your own subscription) walks you
through code one piece at a time, what you decide collects in a batch of findings, and nothing in the
reviewed tree changes.

## Install

You need:

- Rust 1.97 or newer with the `wasm32-unknown-unknown` target, and `just`;
- `wasm-tools` 1.263 or newer and `wac` (`wac-cli`) 0.12 or newer;
- a `clang` that targets `wasm32`, which Apple's does not: `brew install llvm`;
- Claude Code (`claude`) on `PATH`, signed in to a subscription.

```sh
just install    # quack into ~/.cargo/bin, the review skill into ~/.local/share/quack
```

To run it from the checkout without installing:

```sh
just components
cargo run --release -p quack -- ~/code/some-repo
```

## Run

```sh
quack ~/code/some-repo    # a new review of a directory; the current one by default
quack resume              # reopen the latest review of this directory
quack list                # the reviews of this directory
quack config              # open the settings file
```

Tell the agent what to look at. It proposes a plan; `/begin` accepts it, and "next" (or `/next`) moves the
walk on. To review a pull request, start quack in a clone of its repository and say "review PR 42". `/batch`
writes the findings to a file, and `/help` shows every key and command.

| key | does |
|---|---|
| `Enter` | sends what you typed to the agent |
| `Tab` | moves between the panes and the input line |
| `C-x ?` | shows the help |
| `C-c` | interrupts the agent |
| `C-x C-c` | quits; the review can be resumed |

Keys are Emacs's by default; `keys = "vim"` in the settings gives Vim's.

## More

| page | what is in it |
|---|---|
| [Running a review](docs/running.md) | every command and flag, pull requests, resuming, where sessions are kept, your notes for the agent |
| [The review](docs/review.md) | depths, your read before the agent's, second opinions and second looks, digging into code, bookmarks, scores |
| [Keys](docs/keys.md) | every key in both styles, searching, commands for the keys |
| [Reading the code in your editor](docs/editor.md) | having Emacs, Neovim or another editor show each piece |
| [Settings](docs/settings.md) | each setting and where its value comes from |
| [What the agent may reach](docs/permissions.md) | files, git history, GitHub and the web, and what is asked first |
| [The screen](docs/screen.md) | the marks the agent writes with, arranging the panes, colours and motion |
| [Building and testing](docs/development.md) | the test gate, the `just` recipes, how the components are built |

The design is described in `CLAUDE.md`, and the contracts between the host and a skill are in `wit/`.
