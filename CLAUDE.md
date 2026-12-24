# CLAUDE.md: Bombers, the brain

Bombers itself: what it can do, keys, settings and themes, and later what is open,
sound, the user's own AI connection, and the one installer. It holds the logic and has no
look. Happy Mask (`../happy-mask`) is the look. Termina, Communion and Link stay whole
without it and don't know about each other. The user's calls, kept apart from
suggestions, and what comes next: `../docs/features/bombers-notebook.md`.

## The folder

```
scripts/check.sh        fmt, clippy (warnings fail), tests: the one check run
themes/                 the built-in themes. All but `happy-mask` are Omarchy's, with their licence
crates/shared/src/      what the brain and whatever talks to it both use. Happy Mask will depend on it
  list.rs               a thing on the list, and something to do, as it is typed
  key.rs                a key, written GPUI's way
  find.rs               the search
  colours.rs            a theme, filled in
  say.rs                the messages
  home.rs, line.rs      the folder, and the line on this PC
  start.rs              reaching the brain, and starting it
  talk.rs               for a look: a line that stays open, on its own thread
crates/brain/src/       a library, and `bomb` over it
  list.rs               the one list
  settings.rs           what can be set, how it starts, and what the user chose
  keys.rs               the keys it comes with, and the user's own
  themes.rs             reading Omarchy's themes
  room.rs               everyone talking to the brain, and what it does for them
  stay.rs               the brain while it is on
  command.rs, show.rs   what is typed, and how it looks
crates/brain/tests/     the real `bomb` with a real brain and pretend windows
```

## How it works

- One program is the brain (`bomb stay`, hidden). A window or a typed command starts it, and
  both talk to it over a local pipe, one JSON message to a line. It leaves 10 seconds after
  the last one hung up.
- Someone who connects gets everything once, and then only the part that changed.
- A thing on the list is done by the brain (theme, settings) or by a look (open, split). A look
  says what it can do and what it has to open. Its own things it does itself, straight away, with the
  same function a typed command reaches through `Do`.
- What is typed for a look goes to the one last used.
- A key belongs to a line as it is typed: `theme`, `open weather`, `theme nord`. A line that isn't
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
- Which commands and keys there are is settled with the user.
- One heavy job at a time: ask Conductor for a GO before `scripts/check.sh` or a full build, and say when the
  PC is free. Small rebuilds are fine.
- Run the script as `./scripts/check.sh`. Plain `bash` can be the Linux one on this PC.
- Commit and push (`tabuhana/bombers-notebook`, public) when a piece is done and its checks pass,
  without asking.
- Never use the user's real name in code, comments or commits.
