# CLAUDE.md: Bombers, the brain

Bombers itself, the application: what it can do, keys, settings and themes, staying on
in the background, and later what is open, sound, the user's own AI connection, and the one installer. It holds the logic and has no
look. Happy Mask (`../happy-mask`) is the look. Termina, Communion and Link stay whole
without it and don't know about each other. The user's calls, kept apart from
suggestions, and what comes next: `../docs/features/bombers-notebook.md`.

## The folder

```
scripts/check.sh        fmt, clippy (warnings fail), tests: the one check run
themes/                 the built-in themes. All but `happy-mask` are Omarchy's, with their licence
crates/shared/src/      what the brain and whatever talks to it both use. Happy Mask depends on it
  list.rs               a thing on the list, and something to do, as it is typed
  key.rs                a key, written GPUI's way
  find.rs               the search
  colours.rs            a theme, filled in
  say.rs                the messages
  home.rs, line.rs      the folder, and the line on this PC
  start.rs              reaching the brain, and starting it
  talk.rs               a line that stays open, on its own thread
crates/brain/src/       `bombers.exe`
  list.rs               the one list
  settings.rs           what can be set, how it starts, and what the user chose
  keys.rs               the keys it comes with, and the user's own
  themes.rs             reading Omarchy's themes
  room.rs               everyone talking to the brain, and what it does for them
  stay.rs               the brain while it is on
  open.rs               opening Bombers, and starting the look
  desktop.rs            the icon by the clock, and all talk with Windows' own windows
  startup.rs            starting with Windows
crates/brain/tests/     the real program with a real brain and pretend windows
```

## How it works

- `bombers.exe` is the application, not a command to type (the user's call; there is no `bomb`). Opened, it
  starts the brain if it isn't on and asks it to show the window. The brain is the same program with `stay`,
  hidden. It starts `happy-mask.exe`, which lies beside it.
- A window that is started by itself starts the brain too. They talk over a local pipe, one JSON message to a line.
- With `background` on, the brain stays on with its icon by the clock. With it off there is no icon, and it leaves
  10 seconds after the last one hung up. A test turns it off first, or it leaves brains and icons behind.
- Quitting tells everyone `Quit`. The windows close, the brain waits up to 5 seconds for them, and nobody who
  heard it starts the brain again.
- Starting with Windows is off until the user turns it on. Only the usual folder can: a test never gets to Windows.
  Turned off in Windows' own settings, it is off here too.
- Someone who connects hears nothing before `State`, gets everything once, and then only the part that changed.
- A thing on the list is done by the brain (theme, settings) or by a look (open, split). A look
  says what it can do and what it has to open. Its own things it does itself, straight away, with the
  same function that `Do` reaches from elsewhere, such as an AI later.
- What is asked elsewhere of a look goes to the one last used.
- A key belongs to a line, as it could be typed in the menu: `theme`, `open weather`, `theme nord`. A line that isn't
  finished, like `theme`, opens the menu there.
- Changes that come close together are saved and told once, and `Done` comes after the save.
- `settings.toml` holds only what the user chose, so what they never touched can get a better start later.
  What isn't understood in it stays. A file that can't be read is kept aside, never written over.
- Corners, border, gaps and font are remembered by each material. Glass and frost are glass's only.
- A theme can say what items are made of, in `happy-mask.toml` beside its colours. The next theme that
  doesn't say brings back what the user had (`before-theme`), unless they picked a material in between.
- The user's own themes are in `themes` in its folder, which is watched: a new one shows by itself.
- Its folder is `.config/bombers` in the user's own folder, or what `BOMBERS_HOME` names. Each
  folder has a brain of its own.
- A new setting is one entry in `settings.rs`; something new a look can do is one line in `list.rs`.
- `SPEAKS` goes up when a message changes so that the other side can't read it.

## Rules

- The brain never draws, and never says where something goes on a screen.
- No comments except a short why. Small files, plain names, nothing nobody asked for.
- Every piece has a test, in a folder of its own. A correction from the user becomes a check.
- Nothing in a theme is ever run.
- What is on the list, and which keys there are, is settled with the user.
- One heavy job at a time: ask Conductor for a GO before `scripts/check.sh` or a full build, and say when the
  PC is free. Small rebuilds are fine.
- Run the script as `./scripts/check.sh`. Plain `bash` can be the Linux one on this PC.
- Commit and push (`tabuhana/bombers-notebook`, public) when a piece is done and its checks pass,
  without asking.
- Never use the user's real name in code, comments or commits.
