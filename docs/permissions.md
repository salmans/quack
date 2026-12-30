# What the agent may reach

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
