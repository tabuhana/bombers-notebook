# CLAUDE.md: Bombers, the brain

Bombers itself, the application: what it can do, keys, settings and themes, sound,
the user's own AI connection, staying on in the background, and later what is open and the one installer. It holds the logic and has no
look. Happy Mask (`../happy-mask`) is the look. Termina, Communion and Link stay whole
without it and don't know about each other. The user's calls, kept apart from
suggestions, and what comes next: `../docs/features/bombers-notebook.md`.

## Words

The user's: **pre-built apps** are what comes inside Bombers (Calendar, Moods, Money, Clock, Weather, Notebook,
Fitness, Habits, Music). **Apps** are only what Link makes. **Games** are neither and are never built in. Keep to them
wherever a person reads. In the code a pre-built app is a `part` and an app is `added`. The menu on Alt+Space is called
Open, and its id is still `apps`, since the user's own keys may have it.

## The folder

```
scripts/check.sh        fmt, clippy (warnings fail), tests: the one check run
themes/                 the built-in themes, Omarchy's with their licence. Ours are `happy-mask`, `glass`, `acrylic`, and
                        `harbour`, `porch` and `sea-wall`, which are taken from paintings and say a `ground` and a `sky`
crates/shared/src/      what the brain and whatever talks to it both use. Happy Mask depends on it
  list.rs               a thing on the list, and something to do, as it is typed
  key.rs                a key, written GPUI's way
  find.rs               the search
  colours.rs            a theme, filled in
  say.rs                the messages
  ai.rs                 what is said about the person's own AI
  lock.rs               what is locked, and the one answer to whether something may be shown
  see.rs                what a look can show of the pre-built apps, the music, the weather and this PC, and how it changes it
  parts.rs              what is in the pre-built apps: calendar, fitness, habits, moods, money, clock, notebook
  sound.rs, sound.js    what can be heard, and the script that sets a web page's level
  home.rs, line.rs      the folder, and the line on this PC
  start.rs              reaching the brain, and starting it
  talk.rs               a line that stays open, on its own thread
crates/brain/src/       `bombers.exe`
  list.rs               the one list
  settings.rs           what can be set, how it starts, and what the user chose
  keys.rs               the keys it comes with, and the user's own
  themes.rs             reading Omarchy's themes
  mixer.rs              how loud each thing should be, and which one the play key is for
  speakers.rs           which speakers this PC has
  play_key.rs           the play key, and what Windows shows of what is playing
  showing.rs            what is on everyone's screen, kept up only while somebody looks
  weather.rs            the forecast, and finding a town. moon.rs: how full the moon is, and when it is up
  music/                the player. mod.rs: the list and what comes next; song.rs: one song on its own thread;
                        source.rs, aac.rs, net.rs, hls.rs, ts.rs, titles.rs: files and stations, read; resample.rs,
                        stretch.rs, equal.rs: how it sounds; pipe.rs, out.rs: to the speakers; spectrum.rs;
                        files.rs: folders, tags and covers; stations.rs: finding one
  notes/                the pre-built apps, out of the user's notes in Termina. mod.rs: the thread that reads
                        them; book.rs: what may be read, and every change; set.rs: a piece's details; repeat.rs;
                        pages.rs: the notebook; meant.rs: what a typed line could be; units.rs: what a bare weight
                        was in; one file for each of them
  apps.rs               the apps that were added with Link, and opening one
  clock.rs, bell.rs     timers, Pomodoro and reminders, and what they sound like
  monitor.rs            how this PC is doing. cards.rs and network.rs ask Windows for a part of it
  ai.rs                 talking to an AI, over the internet or on this PC
  answers.rs            what it is being asked, and by whom
  lock.rs               what is locked, what the PIN has opened, and the wait after a wrong one
  pin.rs                what is kept of the PIN
  confirm.rs            Windows asks whether it is the user, for a forgotten PIN
  store.rs              the AI's keys and the lock, in Windows' own password store
  asker.rs              which of Bombers' own programs is talking
  room.rs               everyone talking to the brain, and what it does for them
  stay.rs               the brain while it is on
  open.rs               opening Bombers, and starting the look
  desktop.rs            the icon by the clock, and all talk with Windows' own windows
  startup.rs            starting with Windows
  region.rs             how Windows writes days, hours, units and money, which counts until the user picks
crates/brain/tests/     the real program with a real brain, pretend windows and a pretend AI
```

## How it works

- `bombers.exe` is the application, not a command to type (the user's call; there is no `bomb`). Opened, it
  starts the brain if it isn't on and asks it to show the window. The brain is the same program with `stay`,
  hidden. It starts `happy-mask.exe`, which lies beside it.
- A window that is started by itself starts the brain too. They talk over a local pipe, one JSON message to a line.
- With `background` on, the brain stays on with its icon by the clock. With it off there is no icon, and it leaves
  10 seconds after the last one hung up, whatever else happens. A test turns it off first, or it leaves brains and icons behind.
  It only thinks about that when something happens, so whatever keeps it on has to wake it when it ends, as the window does.
- Quitting tells everyone `Quit`. The windows close, the brain waits up to 5 seconds for them, and nobody who
  heard it starts the brain again.
- Starting with Windows is off until the user turns it on. Only the usual folder can: a test never gets to Windows.
  Turned off in Windows' own settings, it is off here too.
- Someone who connects hears nothing before `State`, gets everything once, and then only the part that changed.
- A thing on the list is done by the brain (theme, settings) or by a look (open, split). A look
  says what it can do and what it has to open. Its own things it does itself, straight away, with the
  same function that `Do` reaches from elsewhere, such as an AI later.
- What is asked elsewhere of a look goes to the one last used.
- Whatever opens something, such as a picture on Home, holds a line of the list: `open weather`, `start a-board`,
  `play chess`, `page <id>`, `web https://example.com`. So a key and the bar can have it too, and it is checked in one
  place. `shared::address` lets nothing through but the web, and only the user's own window opens one.
- A key belongs to a line, as it could be typed in the menu: `theme`, `open weather`, `theme nord`. A line that isn't
  finished, like `theme`, opens the menu there.
- A taken key is only given away `from` what the user agreed to. What loses its key has the one it came with, if
  that is free. Putting a key back forgets the user's own, so the file holds only what they changed.
- Changes that come close together are saved and told once, and `Done` comes after the save.
- `settings.toml` holds only what the user chose, so what they never touched can get a better start later.
  What isn't understood in it stays. A file that can't be read is kept aside, never written over.
- Corners, border, gaps and font are remembered by each material. Glass and frost are glass's only.
- A theme can say what items are made of, in `happy-mask.toml` beside its colours. The next theme that
  doesn't say brings back what the user had (`before-theme`), unless they picked a material in between.
- The user's own themes are in `themes` in its folder, which is watched: a new one shows by itself.
- Its folder is `.config/bombers` in the user's own folder, or what `BOMBERS_HOME` names. Each
  folder has a brain of its own.
- Whoever plays something tells the brain (`Ask::Sounds`), hears how loud it should be (`Tell::Mixer`), and sets
  that itself. Never through Windows' own mixer: that keeps one level for every web view on the PC, other programs'
  too, and remembers it.
- `level` has everything in it: the main volume, its own, mute, and the rules. Music is quieter during a call and
  stops for a game that has its own; the town is quieter than anything else that plays.
- A page with `sound::IN_PAGE` is silent until it is told a level. It needs `sound::SPEAKERS_LEAVE` to use chosen
  speakers, which doesn't open the microphone. The web view needs `HardwareMediaKeyHandling` off, or it takes the
  play key for itself.
- Only the user's own Bombers takes the play key, never one with a folder from `BOMBERS_HOME`.
- `Thing.of` is what it can be done for one of: pre-built apps for the theme, what can be heard for volume and mute.
- Bombers asks the AI itself (`Ask::Question`, then `Tell::Words` and `Done`). A tool never gets the key, only the
  answer, and gets none while its switch (`ai-link`, `ai-agent`) is off. Both start off. Turning one off, or
  disconnecting, stops an answer halfway. With the last AI gone they are all off again.
- Which tool is asking is what Windows says the program is, and it has to lie beside `bombers.exe`. What it says
  of itself counts for nothing.
- Only Bombers' own window can connect an AI, choose one or turn a switch on (`is_the_users`). When an AI can do
  things from the list, Happy Mask must never pass those on for it.
- A key is kept in Windows' password store with the one address it is for, and goes nowhere else: no redirects, and
  no plain http except to this PC. It is a `Secret`, which prints as nothing. It comes in with `Ask::Connect` and
  is never typed as a line, because lines are kept.
- Whether something may be shown has one answer, `Lock::shows`, for every pane, widget, search and tool. Nothing
  else decides it. Without a PIN nothing is locked, which is how it begins.
- What the PIN opened is only remembered while Bombers' window is there. Opening one section opens no other, also
  not from inside a Bombers that was locked as a whole. What gets locked closes at once.
- The PIN comes in with `Ask::Lock`, only from Bombers' own window, and is kept as what Argon2id makes of it, in
  Windows' password store together with what is locked. If that can't be read, Bombers doesn't start: it would be open.
- A try is counted and saved before it is looked at, and each wrong one doubles the wait, up to an hour. One at a time.
- The wait is counted with a clock nobody can set; the time that is kept is only for after a restart.
- A sound says which `section` it is from. While that is closed its name and song are hidden, also in Windows.
- A look says all that it shows (`Ask::Sees`), and gets each of those whole (`Tell::Seen`), at once and whenever it
  changes. What nobody looks at isn't read. A locked section answers `Seen::Locked`, and nothing more.
- The forecast is Open-Meteo's, which asks to be named beside it. It hears nothing but the town the user picked, and
  is asked again after half an hour, only while the weather is on a screen. No town is ever guessed. The moon is worked out here, in `moon.rs`.
- Bombers plays the music itself, so it goes on with the window closed, unless `background` is off. The list, the place
  in it and the stations that are kept are in `music.json`, and pictures out of songs in `covers`.
- Only the user's own Bombers is ever heard. With a folder from `BOMBERS_HOME` it all runs, as long as it would, silently.
- Each song has a thread that reads ahead by half a second. Another song just begins in the pipe, and the old thread
  ends by itself, because whoever has to tell it something is gone. Nothing waits for a slow station.
- Paused, the speakers are let go after 5 seconds, so that the PC can sleep. A station isn't paused but left.
- A list from the internet only ever leads to the internet, never to a file on this PC.
- Stations are from Radio Browser's list, which is free to use. SomaFM's own rules forbid other programs.
- The pre-built apps keep nothing of their own: all of it is notes in Termina, as `tatl` would write them, and the user can
  type them there. Only timers and Pomodoro are here, in `clock.json`. `TATL_HOME` says where the notes are; a folder
  from `BOMBERS_HOME` has its own in `termina`. Only `notes/` talks to Termina's library, on one thread.
- What is asked for in one `Ask::Write` is done together or not at all, and one undo takes it back. `#0` is what its
  first change made. A detail nobody here knows is kept as it was.
- Something can be in several places. If one of them, or the thing itself, is in a locked pre-built app, it is hidden.
  Undo is refused while any of them is locked, because nobody can tell beforehand what it would bring back.
- Money is counted in the smallest coin, never in fractions. A line no amount can be read from is counted in
  `unread`, and never guessed.
- A weight keeps the unit it was typed with: `135 lb`. The setting `weight` says what it is shown in, and what a bare
  number is. One typed in `tatl` without a unit is what the setting was when it was written, so `weights.json`, beside
  the settings, keeps since when each counted.
- What a write changed is shown before its `Done`. So whoever types keeps what they have until nothing they sent is
  waited for any more, and then takes what was shown last.
- Bombers runs Link's program, `bottle.exe` beside it, and doesn't use its code. `start` is passed on to a look that
  says it can do it. Without one it opens in Link's own window, and answers once that is there. So does one with an `own_window`, always: it
  can't be shown in another. Names of apps are strangers' words: plain text, never longer or odder than they look.
- What the Bombers from before kept comes over in `notes/old`, before any pre-built app opens. That Bombers is still used, so
  its folder is only ever read: the records are copied first and the copy is opened. A test never sees the user's own,
  only an `old` folder in its `BOMBERS_HOME`.
- It only adds. `from-old-bombers.json`, beside the notes, says what is over, by the ids it had there, so nothing comes
  twice, also when the user threw it away here. The notes are copied once, the first time (`before-old-bombers.db`), and undo stops there. Each thing is read
  back, and one that isn't what it was doesn't come. What didn't come is counted with why, never in the user's words.
- An app of the old Bombers that has a `carry` record keeps everything in the records, and its file is only from before.
- A person of the old Bombers becomes a section at the top, or goes into the one the user has already. The list of what
  is over is what says that a section is a person; nothing in Termina does. What a tie was called is a line on both
  pages, since the old one never said which way it goes.
- What has no place here yet, such as pictures of people, is in that list under `waits` and never under `came`. A Bombers
  that has a place for it gives it the same keys, and it comes.
- What a game had saved there is copied as it is, beside the notes in `from-old-bombers.games`, at every start until the
  old one is gone. So a game that comes later finds its own. It asks with `OldSaves` when it opens, and Fuse and the game
  know what the files mean, not Bombers. It is only said to have come once a window has the game (`Look.games`). So the card waits for a window.
- A drawing is what was done, in turn. An eraser and a fill only know what was drawn before them, never the text.
- When a game was last played is known from its sound, which is there for as long as it is open.
- Every point of the rain map counts as a question to Open-Meteo, which gives 600 a minute for free and only to programs
  without ads or subscriptions. So it has few points and is good for an hour. The land under it is `weather/outlines` in
  Astral's library, made from Natural Earth (public domain) by `scripts/outlines.py`. It is the whole world, so nobody
  hears where the user looks.
- What is the same for everybody and isn't needed to start comes from Astral, through `library.rs` and nothing else.
  `cup get` fetches and checks it. Each version has a folder of its own that never changes, since Windows moves no folder
  while something in it is open. Nothing of the user's is ever kept in there: it is cleared when the disk gets full.
- A timer is an end, never a count, so a PC that slept is right at once. A reminder that was missed rings once.
- The look shows what rang, and Windows does too while the user is in another program. While Clock is locked nobody
  is told what it was.
- Alt+Space belongs to Bombers only inside its own window. It is never taken from the rest of Windows.
- With a `pretend.json` in a folder that isn't the user's own, everything on the screen is answered from it: no
  internet, no sound. It is a list of `{"see": ..., "seen": ...}`, as in `Tell::Seen`.
- What is in the bar at the bottom is kept here (`Chosen.bar`), as lines that could be typed.
- A number this PC doesn't tell is left out, never made up. A processor's heat only counts once it has moved.
- `lock` without a PIN has the look open `locks`, where one is made.
- Anyone may close (`lock`). While all of Bombers is closed only what is in `WHILE_LOCKED` is done.
- It hides, and scrambles nothing: whoever opens the files elsewhere can read them. The settings have to say so.
- With no AI connected, nothing of it is on the list. That is also how a look knows whether to show the Agent icon.
- Which ways of connecting each maker allows is in the brief. Nobody's plan is used unless its maker says it can be.
- A new setting is one entry in `settings.rs`; something new a look can do is one line in `list.rs`.
- `SPEAKS` goes up when a message changes so that the other side can't read it.
- `VERSION` goes up with every version the user gets, also when only Happy Mask changed: change that one line first.
- Opening a newer Bombers makes the older one quit the proper way, and waits for it. Opening an older one only says
  that a newer one is open. A tool that connects never makes anyone leave, and neither does starting with Windows.
- What two versions have in common never changes: `Hello` with `speaks` and `opens`, `Refused`, `Quit`, one JSON
  message to a line, and the names of the lock and the line. Up to 16 they are asked with `Do` and `quit`.

## Rules

- The brain never draws, and never says where something goes on a screen.
- No comments except a short why. Small files, plain names, nothing nobody asked for.
- Every piece has a test, in a folder of its own. A correction from the user becomes a check.
- Nothing in a theme is ever run.
- Tests never talk to a real AI, and take what they put in Windows' password store out again.
- A test that starts programs does it in a `Folder`, which ends them when the test fails.
- Tests make no sound, and change none of Windows' own. The one that takes the PC's play key for a moment is run
  by hand: `cargo test -p bombers-brain --lib -- --ignored`.
- What is on the list, and which keys there are, is settled with the user.
- One heavy job at a time: ask Conductor for a GO before `scripts/check.sh` or a full build, and say when the
  PC is free. Small rebuilds are fine.
- Run the script as `./scripts/check.sh`. Plain `bash` can be the Linux one on this PC.
- Commit and push (`tabuhana/bombers-notebook`, public) when a piece is done and its checks pass,
  without asking.
- Never use the user's real name in code, comments or commits.
