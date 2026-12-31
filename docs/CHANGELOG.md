# 开发纪事 / Changelog

> 本文件保留自项目前期开发里程碑记录（原 README 正文），其中出现的 jiyin 为历史内部代号，现已统一对外名称 **红尘之音 / Hongchen Zhiyin**。新版本功能说明见 GitHub Releases。

# jiyin

A native desktop music player in Rust, built on GPUI Kit. It is a faithful port of
[MyGo Music](https://github.com/egoist/mygo-music) (Go, MyGo UI): the same architecture, the
same plugin API and plugin community, and the same interface and interaction model, with room
reserved for features this port has not built yet.

## Why AGPL-3.0

MyGo Music is licensed AGPL-3.0. This project translates its architecture and code, so it is a
derivative work and is distributed under the same license.

## Workspace

| Crate | Purpose |
| --- | --- |
| `jiyin-core` | Music models and the `Source` trait, mirroring `internal/music/music.go` |
| `jiyin-plugin` | JavaScript and TypeScript plugin runtime, manifests, installs and the community index |
| `jiyin-player` | Queue, playback engine and audio cache |
| `jiyin-local` | The built-in local-file source |
| `jiyin-lyrics` | LRC parsing, timed lines and word timing |
| `jiyin-speech` | Podcast captions (interface reserved) |
| `jiyin-ui` | Shared views and theme tokens |
| `jiyin-platform` | Tray, media keys, notifications, single instance |
| `jiyin-app` | The application: state, routing and windows |

## Status

- M0: plugin compatibility (manifest, discovery, QuickJS runtime, host API, built-in
  TypeScript transpilation) — done.
- M1: core skeleton, lyrics, and the local source (scan, tags, covers, library) — done.
- M2: playback engine (rodio, queue, shuffle/repeat, radio feed, streaming cache, remote
  sources, ReplayGain) — done.
- M3: main interface on GPUI Kit — the window, sidebar with search, home, browse, album,
  artist, playlist and search pages, and a player bar scrubbed and turned up by dragging —
  done.
- M4: Now Playing — the view and its panes: lyrics, Up Next, the stage over the whole pane,
  and the cover wall — done.
- M5: platform integration — one copy at a time, the keyboard's media keys, the system's Now
  Playing, the tray with its icon and menu, closing to the tray, and keeping where playback was
  left — done.
- M6: extension points and theming — light, dark or the system's look, kept between runs, and
  the settings each source asks for, so a plugin can be set up in the app — done.
- M7: the window drawn as MyGo draws it — the desktop's title bar gone, the window's buttons
  along the page's top strip and the sidebar's head dragging the window, settings kept off the
  UI thread, and each source introduced once rather than every frame — done.
- M8: MyGo's palette and player — the sidebar, cards and headings at MyGo's measurements, the
  player bar floating over the page at 84, and Now Playing its own dark room — done.
- M9: Now Playing's window buttons over its dark ground, and the window drawn only when
  playback or the page moved — done.
- M10: a way in — with no music yet, Home asks the local source for folders through the
  desktop's own picker, then shows what it found once it has looked — done.
- M11: the app in its own colors and words — the icon in the executable, the window and the
  tray; Chinese or English from Settings, or whatever the system speaks; and the sidebar with
  its sources under the name, Settings at the foot, and a way back to the last search — done.
- M12: Now Playing as MyGo draws it — the cover, the words and the panes at MyGo's
  measurements, and the view rising over the page rather than replacing it — done.
- M13: Settings in a window of its own — 780 by 640, opened from the sidebar, with the app's
  look, language and each source's settings in it — done.
- M14: the pages at MyGo's measurements — the heading and the sections in their places, a song
  row 54 high with its cover and its album when the page has room, and cards so many to a row
  as the page fits, lifting under the pointer — done.
- M15: what the pointer found broken — Settings opens once the page it draws on has stopped
  updating, Now Playing's close and window buttons answer where they are drawn, and the sidebar
  lists the source's playlists under My Playlists and Saved Playlists — done.
- M16: the stage and the wall as MyGo draws them — one line at a time over the stage with the
  translation and the line coming next along its foot, the wall a plane of 112 covers with the
  song playing over them and its own bar, brought to the cover playing when it opens — done.
- M17: the pages' heads — a page the source made up headed with its round portrait and its
  description a line to a line, or with the description alone; and a search that goes on a page
  at a time from the foot of its list — done.
- M18: what a song's credits open — a song's artists and the album beside it open their pages, as
  an album's artists do; an album's page keeps no album column, and an artist's page shows their
  albums by the year alone — done.
- M19: a page with nothing, and one that would not load — the empty words at MyGo's size and place,
  a failure said in the middle with a way to try again, and a song's number turning into a play
  mark under the pointer — done.
- M20: the heart that says a song is liked — a heart at the row's end once the pointer is on it,
  and always in the bar and over Now Playing's cover, filled in the accent's color once the source
  says it is liked, and asking it once about each song a page shows — done.
- M21: the buttons that keep an album or follow an artist — Save and Follow at the head of their
  pages, turned to Saved and Following at once and going back if the source refuses, in MyGo's
  36-high pill — done.
- M22: the search field atop the sidebar — 32 high in MyGo's rounded field, the magnifier under
  its start and a clear button at its end, a list of the searches before when it is empty and of
  what the query may be after once typing pauses, kept in the settings — done.
- M23: the search list under the field walked by the keyboard — the up and down arrows move
  through its options with the current one lit as MyGo's combobox lights it, Enter takes the one
  lit or searches the query as typed, Escape puts the list away, and the list stays legible past
  the field's width up to MyGo's limit — done.
- M24: the speaker at the end of the player bar as MyGo draws it — its waves follow the volume,
  the wheel over it turns the volume a fixed step per notch and proportionally on a touchpad,
  and a click opens the upright slider in a 52-wide popover above it with the percentage, the
  arrow pointing at the speaker, the accent track and the knob in MyGo's popover colours — done.
- M25: what the player bar says, and the speaker in Now Playing — the empty bar stands in
  MyGo's 48-square note and "Not Playing", the mini cover lifts on a shadow and shows the chevron
  when the pointer is on it, its subtitle says "Buffering…" or the error in the accent where
  MyGo says so, the lyrics and queue buttons do nothing without a song and the lyrics one takes
  the accent while Now Playing is up, and the speaker under Now Playing mutes to the mute icon
  and comes back to the volume it had — done.
- M26: a song's artists and album as links — the cover column, the stage bar, the queue rows,
  the wall's song and the player bar's subtitle draw each artist as a link that brightens under
  the pointer and opens their page, with the album linked after them where MyGo shows it, the
  page opening closes Now Playing first, and names a source has no page for stay plain text —
  done.
- M27: the seek bars thicken under the pointer — the progress bar in the player bar and the
  scrubber under Now Playing's cover grow from 4 to 6 high while the pointer is on them and show
  MyGo's 12-wide knob in the fill's colour with its shadow at the playhead — done.
- M28: a song's menu — right-clicking a song row anywhere, or its queue row, and the three dots
  beside the like under Now Playing's cover, on its stage bar and on the wall's song open MyGo's
  menu: Play Next and Add to Queue put the song right after the current one or at the end (or
  play it when nothing is queued), Copy Title writes its name, Copy Title and Artists writes both,
  Copy Link writes its page, and Go to Artist and Go to Album open those pages where the source
  has them — done.
- M29: the song menu's playlists — Add to Playlist opens a submenu of the listener's own
  playlists the source doesn't keep itself, leaving out the one its page lists it in, and adds the
  song there; on a song's row in an editable playlist's page the menu also takes it out of the
  playlist and moves it up or down where it isn't already at that end, each shown at once and
  put back if the source refuses — done.
- M30: the toast — Play Next, Add to Queue, adding a song to a playlist, following or unfollowing
  an artist, and what failed of liking, saving an album, editing a playlist's songs say what they
  did in a pill over the bottom of the window, in the app's inverted colours, which puts itself
  away after a moment — done.
- M31: making, renaming and deleting the listener's playlists — the My Playlists heading and a
  plus beside it ask for a name in MyGo's dialog, where Enter or Create makes the playlist and
  opens its page, and Add to Playlist offers New Playlist… to make one with the song already
  added; right-clicking one of the listener's own playlists in the sidebar offers Rename…, which
  shows the new name at once and puts it back if the source refuses, and Delete Playlist…, which
  asks first and leaves its page and comes back if refused; Escape or Cancel puts either dialog
  away — done.
- M32: saving and unsaving others' playlists — a playlist the listener didn't make shows Save
  beside its play buttons where the source keeps saved playlists, and clicking it saves it at once
  first among the sidebar's saved playlists, reads Saved on its page, and asks the source, which
  puts it back with the failed toast if it refuses; right-clicking a saved playlist in the sidebar
  offers Remove from Saved, which takes it out of the sidebar and off its page and asks the
  source, putting it back if refused — done.
- M33: the sidebar's built-in pages and the albums saved — a source's savedAlbums entry opens
  MyGo's Saved Albums page of cards, showing the albums it saved as its source lists them, with
  Load more at the foot for the page after and the empty notice when there are none; a source
  that lists no navigation of its own gets the app's pages it can do, in MyGo's order, and an
  entry the source cannot do is left out — done.
- M34: the playlist page's more button — one of the listener's own playlists that the source
  doesn't keep itself shows a three-dots button beside its play buttons, opening the same
  Rename… and Delete Playlist… menu the sidebar offers — done.
- M35: the liked songs page — MyGo's header over the list: the filled heart on its pink-to-magenta
  gradient cover, the Playlist label, the count and the play buttons, then the songs with their
  hearts and Load more at the foot for the page after, the empty notice when there are none, and
  a retry when a page does not come — done.
- M36: podcasts — the sidebar's shows entry lists the podcasts the listener subscribes to as
  cards (or says none are subscribed yet), a show card from the list, search or a browse section
  opens the podcast's page with its cover, publisher link, episode count and description, Play
  and Subscribe/Subscribed pills, and its episodes with published dates, hearts, lengths, the
  song menu on right click and Load more at the foot; subscribing says Subscribed or Unsubscribed
  and goes back with the failed toast if the source refuses — done.
- M37: an episode in Now Playing — an episode's tabs are About and Up Next, and About shows its
  description in place of lyrics, or says it has none, while a song keeps Lyrics, Stage, Up Next
  and Wall — done.
- M38: the radio — the sidebar's stations entry opens MyGo's stations page: the radio card with
  the selected station, Start Listening (or Tuning in… while the source is asked for songs), the
  station switch for two to four stations or a grid for more, and the radio playing the current
  song's cover, name, artists and like/play/pause controls; radio keeps filling its queue from
  the source, says so in a chip over the Now Playing title which a click leaves with a toast, is
  attached again after a restart, and stations in a browse section start playing on click — done.
- M39: a song's menu opens its podcast, and the liked songs page follows the hearts — an episode's
  menu offers Go to Podcast where the source has shows; liking a song on the liked songs page
  moves it to the top once the source agrees, and unliking takes it off — done.
- M40: keyboard shortcuts — Space plays and pauses and Escape leaves Now Playing while not
  typing; with Cmd or Ctrl, F searches, , opens the settings, D likes or unlikes the song playing
  with a toast, L opens or closes Now Playing, 1–4 choose its panes, N makes a playlist, Left and
  Right change what plays, and [ and ] go back and forward — done.
- M41: the account at the foot of the sidebar — a source with an account shows who is signed in once
  it says so (a shimmer while it hasn't), or Sign in to <source> where it can sign in, and clicking
  that opens MyGo's sign-in dialog: the plugin's prompt text and QR code show while it waits, Sign In
  calls the source off the UI thread, Cancel puts the dialog away while a sign-in that finishes
  still counts, and a refused sign-in says why and keeps the dialog open; once signed in, the row
  opens the listener's own page when the source has one, the settings, and Sign Out, which signs
  out at once and says if the source refuses; a source that wants a sign-in to see a page prompts
  once and the page offers a Sign In button back to the dialog — done.
- M42: comments — Now Playing's tabs gain a Comments tab for a source that has comments, carrying
  the count (kept from the last song while the next one loads); the pane shows a box to write a
  comment where the source takes them, posts on Enter or Post (asking to sign in when signed out
  and keeping the draft if the source refuses), lists comments with avatar, author, text, time ago
  and a thumb that likes or unlikes with its count and goes back if the source refuses, loads
  further pages with Load more, retries a failed page, and says when there are none or no more —
  done.
- M43: hot comments in quiet parts — a Top Comments in Quiet Parts switch in the settings (for a source
  with comments, kept as `hotComments` as MyGo does) lets a song's ten most liked comments rise in
  its quiet parts, 8 seconds or longer, from 1.2 seconds in and gone 1 second before the singing,
  one every ten seconds through a long quiet, across all of an instrumental or silent track no
  lyrics at all along; the comments card shows Top Comment, the text, its author and likes and
  takes the lyrics pane or the stage's words in a quiet, and a click opens the comments pane — done.
- M44: downloads, and the settings for what is played and kept — a song a streaming source has offers Download… in its
  menu (never one on disk, one that plays elsewhere, or one unavailable): asked off the UI thread, it saves the
  stream's type and suggests "Artists - Title.ext" in Downloads with what no file name may hold taken out, shows
  Downloading… and then Downloaded《name》, takes a failure back to the sign-in dialog or settings, and saves from
  the cache when the song is kept there; the settings gain Quality (Standard/High/Lossless), Even Out Loudness, kept
  in settings.json as MyGo does and applied to the player at once, and Song Cache, measured in the background as "used"
  with Off/1/2/5/10 GB limits that drop what was played longest ago and Clear to empty it — done.
- M45: where the volume was left — the volume is kept in settings.json as `volume` (0.8 by default, as MyGo's
  settings.Volume is), put back into the player at startup, and kept again whenever it is dragged or scrolled in the
  player bar or Now Playing or muted and unmuted there — done.
- M46: the lossless badge — Now Playing's time row stands a small gold "Lossless" badge between how far the song has gone and how
  far it has left while the stream playing is lossless, by its source's word or a FLAC or WAV stream, as MyGo's
  `isLossless` and `qualityBadge` in `ui_nowplaying.go` do, and takes it away while the next song loads — done.
- M47: Home says the day and hello — its heading is the day of the week with the month and day, then a hello for the
  hour (Good night before 5, Good morning to noon, Good afternoon to six, Good evening after), by the signed-in
  account's name when there is one, replacing the plain Home title, as `homeHello` and `i18n.Today`/`greeting` do in
  MyGo — done.
- M48: the tray's menu — "Open jiyin", separator, Play/Pause, Next, Previous and the new Like/Unlike for what plays,
  separator, the new Settings… that brings up the settings window, separator, Quit jiyin, as `trayMenu` in
  `tray.go` lists them (without Check for Updates), all said in the language the settings ask for when the app starts,
  with the app view made before the tray so its picks reach it — done.
- M49: the empty Home as MyGo draws it — a rounded square with a note icon, a folder for the local source, and what
  its source waits for: while the local source looks through folders, Looking for music… with a note that songs show
  as they are found; with none chosen, Add a music folder with what will be here and a primary Add a Music Folder
  button; with folders but no music, No music found and try another; for a source signed out, Sign in to it and a
  primary Sign In button that opens the sign-in dialog; otherwise Nothing here yet with a search hint when the source
  can search. The local source answers how many folders it holds through a new default `music_folders` on Source, so
  Home tells none chosen from none found — done.
- M50: the plugins page — the sidebar's Plugins entry opens MyGo's plugins page: each source
  as a card with its 40px tile, name and version, where it came from (a link to the repository
  when installed from GitHub, or From this computer) and who is signed in, with Sign In or Sign
  Out as its account asks, what it can reach (the websites, or any website, and the programs it
  asks to start, with Allow Programs or Stop Allowing kept by the plugin) and its settings; the
  local source's card says Built-in and how many songs were found (Looking for music… while
  scanning), with Rescan and Add Folder… and the folders it looks in, each to remove with its X.
  The core Source gains music_count, remove_music_folder, rescan_music, permissions, granted,
  grant_programs and origin_repo, which the local source and plugins answer — done.
- M51: loading skeletons — a page that is still loading stands in with gray blocks in its shape, as
  `ui_skeleton.go` draws them, in place of the Loading… text: Home shows the day and hello lines
  over two rows of card blocks, pages with a cover (album, artist, playlist, podcast) show the 212
  cover block beside lines for what it is and two button blocks, other list pages show a header
  skeleton over rows, and every list page shows eight or more rows of blocks in place of a song's
  number, cover, title, artist, album and length, dropping the album column on narrow windows —
  done.
- M52: the stage's styles — the Stage pane's tabs row gains MyGo's stage style button at its end,
  naming the style showing and opening the menu of the three, as `stageStyles` and
  `stageStyleButton` in `ui_stage_styles.go` list them, kept in settings.json as `stageStyle`
  (left out for Flow, as MyGo's omitempty leaves it): Flow (流光), the classic line set large to
  one side or the middle; Steps (云阶), the line stacked in up to three staggered rows, each with
  its guide bar and its own size, alternating sides; and Tilt (倾诉), the line broken into one to
  four large parts, one leaning italic in the accent, a short tail larger, as `partitaLine` and
  `tiltLine` set them — done.
- M53: Now Playing skeletons — while the comments load, the Comments pane stands in with six
  comment rows of blocks (avatar, name, what was said, the time), and rows further down show two
  more while the next page is on its way as `commentSkeleton` in `ui_skeleton.go` draws them;
  while a song's lyrics load, the Lyrics pane shows seven lines of blocks the size of its words
  (`lyricsSkeleton`) and the Stage shows four wrapped blocks of word size (`stageSkeleton`) in
  place of the message — done.
- M54: searching the settings — the settings window's sidebar gains MyGo's search field atop the page
  list, as `settingsSearch` in `ui_settings.go` draws it: what is typed finds settings across all
  the pages by their label, detail, link or key, or the name of their page, showing each match
  under its page's name in the page's own control, with the title becoming Search Results, no nav
  item selected, a No settings found note when nothing matches, and choosing a page clears the
  search; a test checks the matching — done.
- M55: the tray's menu follows the language — choosing another language in the settings gives the
  tray icon its menu anew in that language, as `refreshTray` in `tray.go` does: the platform's
  tray gains `set_tray_labels`, which leaves the new words for the tray's thread and wakes its
  window with a message, so the next right click reads Open jiyin / 打开jiyin, Play/Pause, Next,
  Previous, Like/Unlike, Settings… and Quit jiyin in the language chosen — done.

- M56: source settings with typed controls — a source's setting now uses the native control only when its
  metadata can be trusted, as `ui_source_settings.go` decides: a select needs distinct values and non-empty
  distinct labels or falls back to the text field, a boolean holding anything but empty, `true` or `false`
  keeps the text field, and an unlisted select value shows first as `Current value [x]` / `当前值 [x]` and
  stays untouched until another option is chosen; a password is typed into a draft and kept by Save
  changes, with Discard changes beside it (both disabled while saving or unchanged), any typed setting
  whose save fails keeps the draft and offers to try again or put the source's value back through the
  source, both in the settings page and the settings window, with the draft held by the app as MyGo's
  `settingEdit` does — done.

- M57: stage sparks — the stage's style menu now marks the style showing with a check and gains MyGo's
  Sparks / 火花 item under a separator, kept in settings.json as `stageSparks`; with sparks on, each word
  of the line sung throws short streaks of the accent, white-hot at first, out from its edge, slowing,
  shortening and fading over 0.6 s, more and farther off the line's last word, drawn on a canvas over the
  stage for Flow, Steps and Tilt, and the app draws the stage every 50 ms while playing for them — done.

- M58: the settings window's keyboard — as the shortcuts in `ui_settings.go` do, Cmd/Ctrl+F puts the
  keyboard in the settings search field from anywhere in the window, and Cmd/Ctrl+W puts the settings
  window away; a test checks which key and modifiers ask for each — done.

- M59: the settings window's pages — beside General, the sidebar now lists MyGo's Playback (Quality,
  Top Comments in Quiet Parts when a source has comments, Even Out Loudness) and Cache (Song Cache with
  the cache's usage, Clear the Cache, disabled while nothing is kept) pages, each with its own icon and
  title, and the search finds the settings of all three pages as well as the sources' — done.

- M60: the Now Playing Style — the General page gains MyGo's Now Playing Style setting (in both the
  settings window and the settings page), kept in settings.json as `playerStyle` (Cover left out, as
  MyGo's omitempty leaves it): Cover shows the album art as before; Vinyl draws a record on a turntable
  with the cover as its round label, grooves and a light turning with playback at 200°/s, and a tonearm
  resting beside the record while paused and lying on it while playing, moving in towards the label as
  the song goes; Cassette draws a cassette whose label holds the cover and title, with two reels turning
  at 150°/s in its window — done.

- M61: flinging the cover — the Now Playing cover (cover, vinyl or cassette) can be dragged across with
  the pointer: it follows the drag, fading as it goes; flung to the left past two fifths of its width it
  plays the next song, to the right the one before, as MyGo's flingable cover does, and released short
  of that it stays on the song it was — done.

- M62: the feature card that leads Home when its first section has songs, as `ui_daily.go` draws it:
  the songs' first cover colors the card and the day's date sits huge and faint behind the words; up to
  three singers and the count sit under the section's title; the play button plays the songs, pauses
  them or resumes them, with Sign In beside it for a source signed out; on wide pages the first three
  songs are listed numbered between with their own play and menu; on narrower ones the first three
  covers show as a sleeve with the first cover's label on a record that slides out while the songs play
  and whose grooves turn with the song, with ripples and a glow around it; a click opens the rest of
  the section where it has a page — done.

- M63: the Experiments page in the settings window and the fog backdrop, as `ui_settings.go` and
  `settings.Fog` have them: Fog Backdrop is kept in `settings.json` as `fog` and can be turned on from the
  settings window or the settings page; while on and a song is playing, Now Playing's dark room becomes
  fog in its cover's colors, with soft blobs of the cover's glow drifting up and fading as the song
  goes, redrawn with the playing song — done.

- M64: smoke on the progress bars, the other experiment in `ui_settings.go` and `ui_player.go`: kept in
  `settings.json` as `smoke`, with a row on the Experiments page and the settings page; while music
  plays and it is on, the player bar's seek bar, Now Playing's bar, the stage's and the wall's fill
  becomes a comet streak brightening to a glowing playhead, and wisps of smoke are shed from the
  playhead in turn, each drifting back along the bar and rising, growing and fading over its life,
  thicker as the song swells, redrawn as the music moves — done.

- M65: the queue pane follows the song playing, as `queuePane` in `ui_nowplaying.go` scrolls it:
  opened, the queue brings the track playing to its top; after that, as the song changes, it scrolls
  just enough to keep the new one in view rather than moving the list at all — done.

- M66: the heart's burst when a song is liked, as `likeButton` and `drawBurst` in `ui_like.go` draw
  it: liking pops a ring out from the heart that swells and thins away, while two rings of seven
  confetti dots in six colors fly out, slowing, shrinking and fading over three quarters of a second;
  the heart also says Like or Unlike for assistive tools — done.

- M67: the wall follows the pointer and sways, as `wallState` and `rowSway` in `ui_wall.go` have it:
  the covers can be dragged every way with the pointer, the wall staying within its bounds, and a tile
  let go of after a drag stays a pan rather than playing its song; while music plays, the rows sway
  gently side to side, neighbours opposite ways, and settle still when it stops — done.

- M68: the Plugins page's tabs and the community's plugins, as `pluginsPage`, `communityPlugins`
  and `listingCard` in `ui_plugins.go` draw them: Installed beside Community, the community tab
  listing GitHub's plugins with the topic in cards, a search field matching names and descriptions,
  loading skeletons, what went wrong with Retry, Load more, and Install on each card — which downloads
  and installs the plugin in the background and takes it in without reopening the app: its source
  joins the app and the player, its settings get their fields, and cards show Installed for it — done.

- M69: installing a plugin from the Plugins page's + menu, as `installMenu` and `installDialog` in
  `plugin_install.go` draw them: From GitHub… opens a dialog asking for a repository as owner/repo or
  its address, downloading and installing it in the background with its progress and what went wrong
  shown there, closing itself when it lands; From a Folder… asks for a plugin's folder with the
  desktop's picker and installs it the same way; Show Plugins Folder opens where plugins are kept — done.

- M70: Now Playing's backdrop is painted from the cover's colors, as `backdrop` in `backdrop.go`
  paints it: a deep gradient of the cover's main color, lighter at the top, the cover itself faintly
  through it, and a soft glow around the upper middle; still, painted once a song, behind the cover
  and the pane, while the fog experiment still takes its place when turned on — done.

- M71: updating and removing plugins, as `pluginUpdateButton`, `pluginUpdateError`, `pluginMenu` and
  `removePlugin` in `plugin_install.go` have them: entering the Plugins page asks GitHub for each
  plugin's latest release and shows what checking came to or a newer version's Update to button,
  which installs it in place and swaps the plugin without reopening the app; each card's more menu
  checks for updates, shows the plugin's folder or asks to remove it in a dialog, whose Remove takes
  it out of the app and player and deletes its folder, its settings kept for a later install — done.

- M72: installing a plugin from a zip, as the From a Zip… item in `installMenu` and
  `installFromDisk` in `plugin_install.go` have it: the + menu asks for a zip with the desktop's
  file picker showing only zip archives, unpacks it in the background, installs the plugin and takes
  it in without reopening the app, with what went wrong shown on the Plugins page — done.

- M73: Now Playing's backdrop fading from one song to the next, as `backdrop` and `backdropFade` in
  `backdrop.go` do it: when the song's cover changes, the last backdrop stays on top and eases away
  over three quarters of a second while the new one shows underneath, repainting as it goes, and the
  last one is forgotten once it is gone — done.

- M74: checking plugins for new versions once a day, as `keepCheckingPlugins` and `checkPluginUpdates` in
  `plugin_install.go` do: when last checked and the newer versions found are kept in the settings as
  `pluginsChecked` and `pluginUpdates`, the app checks at startup and once a day after that when it has
  been a day, and a plugin's Update button is there again after reopening the app, going away once it is
  updated or removed — done.

- M75: showing a plugin just installed on the Plugins page's Installed tab, as `showInstalled` and
  `pluginFrame` in `plugin_install.go` and `ui_plugins.go` do: installing one switches to the
  Installed tab and opens the page, its card is ringed in the accent with a soft glow and scrolled
  into view, and the mark clears when the listener changes tabs — done.

- M76: Now Playing sliding in and out and pulled down to close, as `nowPlayingLayer` in
  `ui_nowplaying.go` does it: opening slides it up from below the window over about a third of a
  second and closing slides it back down, and dragging it down with the pointer follows the pull,
  let go of far enough or fast enough it closes the rest of the way, else it springs back — done.

- M77: the Grow From the Cover experiment, as the setting in `ui_settings.go` and `nowPlayingLayer` in
  `ui_nowplaying.go` have it: off by default, it opens Now Playing as a rounded clip growing out of the
  player bar's cover to take the window and shrinking back into it as it closes, darkening and
  darkening and rounding more as it is pulled down, rather than sliding up from the bottom — done.

- M78: turning plugins off and on from their cards, as `setPluginEnabled` in `app.go` and
  `pluginSwitch` in `ui_plugins.go` do: each plugin card carries an On/Off switch whose label names
  the plugin, off plugins fade their tile and about, hide their permissions and settings, leave the
  player, and disappear from the sidebar's source list, kept in the settings as `disabledPlugins`;
  turning the active one off moves to another source, and the last one on cannot be turned off — done.

- M79: a plugin that needs setting up saying so, as `problem`, `setupNotice` and `pluginFrame` in
  `sources.go`, `ui_settings.go` and `ui_plugins.go` do: a page saying `ErrSetup` marks the plugin,
  keeps what it asked for, opens the Plugins page the first time and says it needs setting up on its
  page; the plugin card shows a dot and what it asked for, or the settings still empty, or that it
  needs setting up, and the mark clears once a page loads — done.

- M80: saying why a page or an install failed, as `problem` in `sources.go` and `installError` in
  `plugin_install.go` do: a page that won't load says what it was ("Couldn't load this album",
  "Couldn't load the stations", "The search failed" and so on) before the source's own words, or
  alone for an unsupported one; the install dialog refuses a repository not written as `owner/repo`
  or its GitHub address, and a missing public repository says so in the listener's language — done.

- M81: hearing why a station would not tune in, as `feed` and `problem` in `ui_radio.go` do: when
  the station keeps failing, a sign-in it wants asks for it once, a setting it needs marks the
  plugin and opens the Plugins page, and anything else says the station didn't answer instead of
  only that it can't play — done.

- M82: one way actions a source refuses fail, as `actionFailed` in `sources.go` does: signing out,
  downloading a song and changing whether a plugin may start programs no longer just say they
  couldn't, but ask for a sign-in or the setting the source wants, marking the plugin and opening
  the Plugins page, or say the change didn't work when nothing else helps — done.

- M83: likes, saved albums, followed artists, subscribed podcasts and liked comments failing the
  way `actionFailed` in `sources.go` has it: when a source wants a sign-in or a setting, the app
  asks for it or marks the plugin and opens the Plugins page, rather than only saying it didn't
  work; anything else still says so — done.

- M84: playlist edits and posted comments failing the way `actionFailed` in `sources.go` has it:
  saving a playlist, adding, removing or moving its songs, renaming, making and deleting one, and
  posting a comment ask for a sign-in or the setting the source wants, marking the plugin and
  opening the Plugins page when it does, or keep their own words when nothing else helps — done.

- M85: labels on the player's controls and cover, as `ui_player.go` and `ui_cover.go` name them:
  the player bar's lyrics button says "About This Episode" while a podcast plays instead of
  "Lyrics", the queue button says "Queue", the transport buttons say Shuffle, Previous,
  Play or Pause, Next and Change Repeat Mode, and Now Playing's cover says "Album Cover", in the
  listener's language — done.

- M86: one way a source's failure is made out, as `problem` in `sources.go` does: a failed
  sidebar playlist load, a failed next page of liked songs, saved albums, a podcast's episodes or
  a search, and failed comments all mark a sign-in or setup the way a page does, asking for it
  once or opening the Plugins page with what was wanted, and say what failed with the source's
  own words when nothing else helps; the sidebar's failed playlists now say so in the listener's
  language — done.

- M87: hearing from the player that a source wants something before a song plays, as `Failed`
  in MyGo's player and `sourceFailed` in `sources.go` do: a sign-in or a missing setting the
  source answers with while playing or while a remote player is driven asks the listener to sign
  in once, or marks the plugin, keeps what it asked for and opens the Plugins page, instead of
  only showing the error in the player bar — done.

- M88: a station's failures the way `radioFeed`, `playStation` and `problem` in `ui_radio.go`
  have them: when a radio asks for more songs and its source refuses, the app asks for a sign-in
  once, marks a plugin that needs setting up and opens the Plugins page, or makes out the station
  didn't answer; tuning in to a station that failed or had nothing to play always says it can't
  play right now after the source's own wants are met — done.

- M89: the radio chip and the player's words in the listener's language, as `radioChip`,
  `exitRadio` and `errorText` in `ui_nowplaying.go`, `ui_radio.go` and MyGo's player have them:
  the chip says "Leave %s" as its label, leaving the radio says "Left %s" rather than only
  naming it, and the player bar and Now Playing say why a song stopped in Chinese as well — done.

- M90: keeping a source's setting and granting it programs the way `saveSetting` and
  `grantPrograms` in `ui_settings.go` do: a setting that would not save says "Couldn't keep the
  setting: %s" over everything, and one that did clears what the plugin needed setting up for,
  reloads the sidebar's playlists and the page showing, and asks again who is signed in; allowing
  programs clears the same and reloads, while refusing them only says so — done.

- M91: who is signed in asked the way `loadAccount` in `ui_account.go` asks it: a source that
  cannot answer marks a sign-in or setup it wants, asks for it once or opens the Plugins page,
  rather than only saying the plugin could not be reached; a first account that arrives when the
  source already asked for a sign-in loads what is personal anew instead of clearing only the
  hearts — done.

- M92: the source last used opened again, as `settings.Source` and `activate` in `sources.go`
  keep it: switching sources writes the source's id to `source` in settings.json, the app starts
  on that source when it is still on, and removing or turning off the one showing leaves the
  first kept in its place — done.

- M93: removing a plugin moves its folder to the desktop's Trash, recoverable, as `removePlugin`
  in `plugin_install.go` does with `trashItem`, rather than deleting it for good while the dialog
  promised the Trash: on Windows through the shell's `SHFileOperationW` with undo allowed — done.

- M94: old tags in the wrong encoding read as Chinese again, and an `.m4a` with ALAC or FLAC
  says it is lossless, as `decodeLegacy` in `scan.go` and `m4aTrack`/`lossless` in `formats.go`
  do: GBK or UTF-8 written where ISO-8859-1 belongs comes back whole in titles, artists, albums
  and lyrics while real Latin-1 stays as it is, and the library index reads once more to pick it
  up; an m4a's sound track is read for its codec so ALAC and FLAC request lossless quality — done.

- M95: plugin install links from the browser followed as `openLink`, `installRepo` and
  `RegisterURLScheme` in `plugin_install.go` do: `mygo-music://install-plugin?repo=owner/repo`
  (also `mygo-music:install-plugin?...`) is read from the command line or handed over from a
  second copy through a window message to the running one, which comes forward and opens the
  Plugins page with the repository in the install dialog's field to confirm; the scheme is
  declared under `HKCU\Software\Classes\mygo-music`, and links to anything else do nothing — done.

- M96: the app's own updates checked on GitHub as the updater `useUpdater` in `updates.go` and
  the Updates page in `ui_settings.go` have them: a new Updates settings page with switches for
  automatic checks (daily, kept as `updateChecks`) and automatic downloads (needing checks, kept
  as `updateDownloads`), the current version and a Check for Updates button, and a tray item
  "Check for Updates…"; the app looks soon after launch and once a day, keeps when it last
  looked as `updatesChecked`, compares `egoist/mygo-music`'s latest release with its version, and
  says Up to date, the newer version found, or that the check failed — done.

- M97: downloading and installing a new version as `Download and Install Automatically`
  and the updater's window have them: when automatic downloads are on, a check that finds a
  newer version fetches its Windows setup `.exe` in the background into `updates` and stages
  it, and the next time the app opens the installer runs in its place; the Updates page offers
  Download Update for a newer version found by hand, Install Update once it is downloaded
  (which runs the installer and quits), or Open Release Page where a release has no Windows
  installer — done.

- M98: cover pipeline as `artCache` in `artwork.go`, `SizedImage` and `Fetch` in `fetch.go`,
  and `headerPlugins.image` in `request_headers.go` have them: `{size}` and escaped
  `%7Bsize%7D` are filled in with the size a cover shows at (600 for large covers and Now
  Playing, 400 for cards, 240 for the record's label, 96 for rows and avatars, defaulting to
  600), remote pictures are fetched off the UI thread with the plugin `requestHeaders` for
  images (only for their hosts, dropped on a redirect elsewhere) and kept under the app's
  `artwork` folder so the same cover is fetched once; while a cover loads or fails, or where a
  song has none, a quiet music note shows in its place — done.

- M99: the covers kept on disk stay bounded as the covers in memory are in `artwork.go`:
  after a cover lands, those asked for longest ago are dropped once the folder takes more
  than 128 MB, keeping the most recent ones; the record's label and rows are fetched at
  smaller sizes, and the artwork folder is set from the app's data directory — done.

- M100: pausing and resuming fade the music out and in as `fade.go` does:
  pause ramps the level down over 180 ms before pausing the output, resume ramps it
  back up over 260 ms, and a session picked up from its middle fades in from silence;
  the listener's volume and the track's gain ride on the faded level — done.

- M101: seeking lands without a click and says when it's buffering, as `player.go` and `starved.go` do:
  playing, a jump pauses the output for 30 ms before landing and plays again once there, its
  position showing where it's going meanwhile; the stream that plays is timed, and a read or
  seek that waits 250 ms on bytes not yet downloaded makes the player report `loading` until
  the wait is over — done.

- M102: the next track's audio is asked for ahead and comes in meanwhile, as `ahead.go` does:
  once the current track plays, the next one's stream is asked of its source and, unless kept
  already or played elsewhere, its download starts and is kept; when its turn comes it plays
  from that without asking the source or fetching again, what was asked for before is let go
  when it isn't next any more, and the last track has nothing after it unless the queue repeats — done.

- M103: pages a source answered are kept and shown again at once, as the caches in `sources.go`, `ui_main.go`, `ui_pages.go`, `ui_browse.go`, `ui_search.go` and `ui_album.go` keep them: a playlist or liked-songs page reopened within 30 seconds shows without asking again, one kept longer shows as it was while it is asked for anew in the background (a failed refresh leaves it as it was), Home stays good for an hour, albums, artists, podcasts, saved albums, stations and searches stay as loaded, each kind keeps up to 24 pages per source (12 searches), and a change the app made meanwhile is not undone by a refresh asked before it — done.

- M104: coming back to the window after being behind asks the source again as `freshen` and `freshenHome` in `ui_main.go` do, and each source keeps the playlists its sidebar listed as the libraries in `sources.go` do: playlists older than 30 seconds are asked for again while their old list stays showing, Home older than an hour is asked for again, the playlist or liked-songs page showing is freshened in place when due, and switching back to a source shows its playlists at once with the changes made before leaving, without asking for them again until they are due — done.

- M105: liked songs refreshed the way `freshenLiked` in `ui_pages.go` does: a first page asked for again replaces the list only if nothing on it changed meanwhile or while more of it was loading, the songs it now lists show liked at once, and songs listed before and gone from it are forgotten and asked about again as their hearts show — done.

- M106: skeletons shimmer as `ui_skeleton.go` draws them: every block rests in its gray (or white over Now Playing), while a lighter soft-edged band sweeps across all blocks in step from left to right over the first 1100 ms of every 1600 ms and rests past the right after, stopping still when the system asks for reduced motion; comments, lyrics and the stage's words shimmer the same way — done.

- M107: going back closes Now Playing before it leaves the page, and the side buttons of a mouse and the browser back and forward keys go back and forward, as `back`, `goForward` and the shortcuts in `ui_main.go` do: forward leaves Now Playing for the page it goes to, and the strip's back and forward buttons say Back and Forward, in Chinese 返回 and 前进, to assistive tools — done.

- M108: the page under Now Playing is not built once Now Playing covers the window all the way, and shows again where it was scrolled when it closes, as `TestCoveredPageKeepsItsPlace` and the scroll states in `app.go` and `ui_main.go` have them: the page and the sidebar have scroll handles of their own that keep their place while covered, a new page starts at its top as `ui_main.go` resets `pageScroll`, and the Plugins page's revealed plugin shares the page's scroll — done.

- M109: the page's top strip and player bar soften what scrolls under them, as the `pageScroll` watch and `edges_test.go` in `ui_main.go` have them: a fade below the strip shows once the page is scrolled down past its top, and one above the player bar while more than the page's room past the foot remains — 48 for Home, podcasts, stations and Plugins, 32 for the lists — each going away at the top, at the end, or on a page that fits — done.

- M110: the settings window starts each page and each search at its top, as the content key and `settingsScroll` in `ui_settings.go` do: the page area scrolls through a handle of its own, and choosing another page, typing a search or picking a page from the results puts it back at the top while the same view keeps its place — done.

- M111: the player measures the spectrum of what it decodes, as `spectrum` in MyGo's `internal/player/stream.go` does: a sampler between the decoder and the output hands every sample on untouched while averaging a chunk of 1024 frames, an FFT measures its 24 bands from 40 Hz to 14 kHz tilted as the ear hears them, and `Player::levels` answers the bands of the chunk playing, dark while paused or stopped; a seek forgets the chunk it left behind — done.

- M112: the equalizers of `ui_kit.go` dance in the app: the row of the song playing shows four bars in place of its number, a podcast episode playing shows them before its heart, and the daily card's button shows them with Playing while its songs play, turning to the pause mark and Pause under the pointer; the bars follow the spectrum of what plays with `barState`'s smoothing — rising 18 a second, falling 6, shaped `v * v * 1.15` and never shorter than 2.5 — at 24 frames a second while they dance, falling to rest when playback pauses — done.

- M113: Now Playing covers the page only open all the way, rested in place and not held, as `npT >= 1 && npShift == 0 && !npHeld` is checked in `ui_nowplaying.go` and `ui_main.go`: pulled down or held, the page and sidebar are built again and show under it as it moves, and once it settles back to rest they stop being built and wait at their scroll places — done.

- M114: the daily card's covers fan out and back in as the pointer enters and leaves it, as `dailyStack` and `stackSpring` in `ui_daily.go` do: the two covers behind slide 10 and 20 left and 2 up, the sleeve lifts 3, following a spring of Go's 600 ms bounce that settles exactly; with Reduce Motion on they stay put — done.

- M115: times round to the nearest second as `clock` in `ui_kit.go` does, so the player's clock reaches 0:01 at half a second instead of holding 0:00, and times and counts show in tabular figures (`tnum`) as `FontFeatures("tnum")` in MyGo's views asks — across the player bar, Now Playing, rows, episodes, podcast lists, daily picks and the queue — so digits keep their columns as they change — done.

- M116: the progress bars show what has downloaded, as `Downloaded` in `player.go` and `scrubber` in `ui_player.go` draw it: a song still coming in keeps its share beside the output, the snapshot carries it as `downloaded`, and both the player bar and Now Playing shade the track up to how much has arrived, so what is buffered shows behind what has played — done.

- M117: dragging the progress bar holds its knob and clock where the pointer is, as `scrubState` in MyGo's `ui_player.go` does: while the pointer presses or drags along the bar in the player bar, Now Playing, the stage or the wall, the fill and the times follow the pointer at once, and letting go or leaving clears the hold so they go back to playback — done.

- M118: the progress bar seeks once, where the pointer lets it go, as `scrubState` in MyGo's `ui_player.go` seeks on release: pressing and dragging only holds the bar and clock under the pointer, even off the thin bar, and letting go seeks there once, kept a second short of the end so it never plays the next song — done.

- M119: a progress bar the pointer holds stays thick and keeps its knob showing even when the pointer strays off the thin bar, and its smoke holds still until it is let go, as `held` and `!st.held` in MyGo's `ui_player.go` scrubber do — done.

- M120: Now Playing remembers whether lyrics or the stage was chosen last, as `LyricsStage`, `lyricsPaneChosen` and `choosePane` in MyGo's `settings.go` and `ui_nowplaying.go` do: choosing either tab, or its shortcut, keeps the choice in settings, the app opens on it, the bar's lyrics button goes to it, and a song after an episode returns to it — done.

- M121: the cover springs back to its place when a short drag is let go, and a quick flick changes the song though it went only a little way, as the cover's drag, swing and `letSwipeGo` in MyGo's `ui_cover.go` do: a drag past two fifths across still goes to the next or previous song, a flick past 2.4 cover widths a second goes at a twelfth across, a short slow drag springs home and settles exactly, and with Reduce Motion on it goes back at once — done.

- M122: two fingers swiping across the cover move it and fling it, as the cover's scroll, `rubber` and `letSwipeGo` in MyGo's `ui_cover.go` do: horizontal trackpad travel drags the cover with it, held back past half its width, and once the fingers rest for 140 ms a swipe past three tenths of the width changes the song while a shorter one falls back — done.

- M123: the cover slides in from the side the song changed toward, as the cover's slide in MyGo's `ui_cover.go` brings it in: going on it comes from the right, going back from the left, half its width away and faded, settling on a spring exactly at rest; with Reduce Motion on it appears in place — done.

- M124: Now Playing's tabs and close button show only while the pointer is in its window, fading in and out over 200 ms as `reveal` in MyGo's `ui_nowplaying.go` does: opening it from the bar, its lyrics or queue button, or the L key brings them in at once, and moving the pointer out of the window fades them away until it comes back — done.

- M125: the parts of Now Playing rise into place one after another as it opens, as `npRise` in MyGo's `ui_nowplaying.go` staggers them: the title and artists first, then the scrubber and the times, the controls, and the volume, each fading in and lifting 24 DIPs over four tenths of the opening, and all gone the other way as it closes — done.

- M126: the page's scroll edges fade in and out over 180 ms rather than snapping, and the top edge shows while the pointer is over the top strip even with nothing under it, as `edgeShown` and `pageTop` in MyGo's `ui_main.go` animate them; opening Now Playing fades both away — done.

- M127: the settings window fades a soft edge in under its header while the page scrolls under it or the pointer is over the header, as `underTop`, `headerHovered` and `edgeShown` in MyGo's `ui_settings.go` show it over 180 ms, and it goes away again at the top of the page or once the pointer leaves — done.

- M128: the volume popover's knob darkens a little while the pointer holds it, as `popKnobPressed` in MyGo's `ui_player.go` draws it, and its percentage shows in tabular figures so the digits keep their columns as the wheel or the slider turns it — done.

- M129: the smoke and glow of the progress bar's playhead follow the bass of what actually plays, as the scrubber in MyGo's `ui_player.go` steps `st.level` from `Levels()` and reads `group(0, 6)`: the low bands are smoothed like the equalizers (rising 18 a second, falling 6), loud music sheds more and brighter wisps and swells the glow and core, and quiet or unmeasured music rests small — done.

- M130: with Reduce Motion on, Now Playing fades in and out in place over 200 ms instead of sliding up or growing from the cover, and its parts and tabs do not rise or stagger, as `npStill`, `npFade` and the Reduce Motion branches in MyGo's `ui_nowplaying.go` keep it — done.

- M131: the player bar's cover is gone while Now Playing grows out of it, as `mini-cover` in MyGo's `ui_player.go` hides it (`npT > 0 && !npStill`), and stays in place when Now Playing opens without growing or with Reduce Motion on — done.

- M132: growing out of the bar's cover, Now Playing is only its cover near the bar while the rest of the card is clear, its ink fading in over the first 0.35 of the open and its backdrop over 0.05 to 0.55, as `nowPlayingLayer` and its `bloom` in MyGo's `ui_nowplaying.go` have it — done.

- M133: Now Playing's cover has a soft glare under the pointer that follows it across the cover and fades in and out over 300 ms on hover, as `glareShader` and `shine` in MyGo's `ui_cover.go` draw it; the retro players keep none — done.

- M134: while Now Playing's cover loads, or when the song has none, it shows a dark diagonal gradient with a large faint note and a hairline edge, as the `missingFn` box in MyGo's `ui_cover.go` draws it, rather than a flat gray tile — done.

- M135: the source switcher sits atop the sidebar with the current source's icon and name, and the plugin runtime and installer were fixed — done.

- M136: the top bar's back and forward buttons only show when there is somewhere to go back or forward to, the Plugins page and its Installed and Community tabs match the original layout, and the player bar is back to its M135 look — done.

- M137: on Windows, frames repaint as soon as anything changes even right after the window opens or while it is hidden then shown again: the VSync worker in a vendored gpui-fast-windows always wakes, so a request made while the window could not present cannot leave the renderer asleep — done.

- M138: installing a plugin asks first, as `installDialog` in `plugin_install.go` does: a plugin downloaded from GitHub or read from a folder or zip waits as a pending install while the dialog shows its name and version, where it came from, the network it can reach, a warning when it may start programs, and Install or Cancel; cancelling drops the download, and nothing installs or shows an error on the Community page until the listener allows it. The dialog now also sits centred on a dimmed backdrop like the others — done.

- M139: the scroll bars match MyGo's ui/scrollbar.go: a thin 6 DIP rounded thumb in an invisible 12 DIP strip at the right of each scroll area, shown only while the pointer is over that area or its thumb is held, widening 2 DIP toward the content while dragged, paging about nine tenths of a view on a press on the strip, and inset under the top bar and above the player bar on pages (settings window in its page, Now Playing queue, lyrics, comments and episode notes in its dark room; the lyric wall has none, as in Go). The Plugins Community page is laid out as ui_plugins.go lays it out: equal-width columns filling the content area, the 240x30 search field with its clear button at the right, the description and card text on the original line heights, skeletons and empty or error states centred, and a 56 high footer that loads the next page as it scrolls into view. The page box now fills the window height so pages scroll and their bars end at the player bar — done.

- M140: a performance and footprint pass. The release build now LTO-links with one codegen unit, strips symbols and aborts on panic (104.8 MB down to 30.8 MB — the bulk of the old size was dead weight and PE symbol tables, the rest is the UI toolkit, the plugin engine and the decoders); cover art fetches share one HTTP agent and a fixed 3-thread pool with a cached placeholder instead of a thread and a TLS handshake per cover; the scroll bars no longer read the pointer position while laying out, so moving the mouse no longer rebuilds the whole view every frame. Long lists are windowed: song lists (54 high rows) and the Now Playing queue (60 pitch) build only the rows on screen behind a measured probe with spacers keeping the height, sharing one queue copy among rows and play clicks, and laying the queue's scroll-to-current out arithmetically rather than by row bounds; a 902-song playlist went from 1.26 GB peak / 925 MB live and 68 ms average render to 36 MB peak / 33 MB live and 3.7 ms average render, the queue scrolls at 1.2 ms average — done.

- M141: community plugins now install from GitHub again — the downloaded archive was never unzipped before the installer looked for `plugin.json`, which made every later download fail with "the plugin has no plugin.json"; the archive is unpacked first, as Go's `Fetch` does. Plugins follow the app's language now: the plugin runtime's locale is set at startup and whenever the language changes, so `host.t()` and a plugin's `locales/zh-CN.json` show Chinese instead of always English. Jiyin now has its own native plugin language, `.jplug` (JSON): a `plugin.json` whose `main` points at a `.jplug` file runs in a small Rust interpreter instead of a QuickJS worker — no compile step, no JS engine, a few KB of memory — with `consts`, `actions` (`let`/`steps`/`return`), `http`/`if`/`foreach`/`store`/`fail` steps, `{{ expr }}` templates with `$map`/`$join`/`$if`/… forms, an expression language with `??`/`||`/`&&`/comparisons/arithmetic/string+ and helpers (`urlencode`, `replace`, `slice`, `setting`, `t`, …); network calls reuse the JS runtime's permission checks, headers and timeouts. The language is documented in `docs/native-plugins.md` and shipped with a working example, `examples/apple-previews`, which searches the iTunes catalog and streams its 30-second previews — done.

- M142: clicks on the player bar no longer pass through it to the hidden song rows beneath (which made opening Now Playing from the bar skip to another track and broke pause/resume), the ticker stops drawing while the window is hidden or minimised and paces itself to what is moving (16 ms during fast stage motion, down to 250 ms when still), and the search suggestions/history popup and source and account menus close when clicking outside them - done.

- M143: the lyrics stage is a per-frame canvas port of MyGo's Flow, Steps and Tilt styles with their spring entry, word lookahead, glow halo, sparks and fading previous line, plus the three breathing dots of an interlude; the lyrics pane fills each word as it is sung; covers, fog and the player bar's playhead smoke use cached SVG radial gradients so they fade smoothly instead of banding in hard rings - done.

- M144: the source, account and search popups dismiss on an outside click without swallowing the click, and cover requests are sized to what is drawn - done.

- M145: the lyrics pane eases to the line being sung over a short slide instead of jumping, its active line is brought a third of the way down the pane (the coordinates `bounds_for_item` and `bounds` return both already include the scroll offset), and the home daily sleeves fetch 320 px art instead of 600 px - done.

- M146: clicking a lyric line slides it to about a third of the way down the pane and the words of the active line light up as they are sung; pausing and resuming keeps the position instead of starting the song over - done.

- M147: the glowing ball of the player bar's smoke playhead now sits on the progress line (it was drawn half the bar's own height too high), and a long playlist no longer squeezes the sidebar's navigation icons — the playlist rows keep their height and scroll in the space below them - done.

- M148: coding agents (Claude Code, Codex, Cursor, VS Code) can use the player over MCP, as MyGo Music's `agents.go` lets them: `jiyin.exe mcp` is a stdio MCP bridge that forwards tool calls to the running app over a loopback port kept in the data folder (starting the app when it isn't running), the app keeps who is connected and what they did lately, and answers tools — get_now_playing, control_playback, search, play, get_queue, get_lyrics, like, list_sources and show_app — plus the vibe, make_playlist and whats_playing prompts. Settings gains a Coding Agents page with the on/off switch, connected agents and their activity, one-click add for each agent (CLI for Claude Code and Codex, install links for Cursor and VS Code, command copied when the CLI isn't installed) and the MCP JSON and command for any other agent - done.

- M149: the MCP tools' answers match the original's shapes and wording: search returns per-source results with `more` and `nothingFoundIn`, play answers `done` + `nowPlaying`, control_playback answers the new now-playing state, get_now_playing includes `liked`, lyrics print inline translations and skip blank lines, and playlist, show, album and artist results carry the same fields - done.

- M150: the MCP tools are complete, all fourteen MyGo Music offers: `get_library` (playlists, liked songs, saved albums, stations, podcasts, recently played, paged), `get_details` (album, playlist, artist, podcast or song by ref), `create_playlist`, `edit_playlist` (add, remove, rename) and `edit_queue` (jump, remove, clear), and `play` takes a station's ref. A station's tracks are tuned through the window like its own stations page does, and radios report their plain name. `play` and `control_playback` answer with what is really playing once it has settled, and the queue's remove and clear are real engine commands with unit tests - done.

- M151: agent answers match the original's wording in errors too, and what agents change shows up in the window at once: a playlist made or edited makes the sidebar and an open playlist page read anew, and liking or unliking updates the like and re-reads an open Liked page. Agent activity reads in Chinese on the settings page and in toasts when the app speaks Chinese, search and bringing the window forward no longer clutter the activity list, and the Coding Agents page uses the original's Chinese wording - done.

- M152: coding agents: an activity that puts a song next reads 已将《…》设为下一首 in Chinese; play with mode now/next/last reports the newly playing song in its done text even when the engine switches songs asynchronously - done.

- M153: playlist covers, image quality and download channels: a playlist that came without a cover picks one from its songs' covers (steady per playlist) in the page header and sidebar; covers are requested at a share of their shown size set in Settings > Cache (100%, 80%, 50%, 30% or any 10-200 typed), with six cover fetchers sharing one connection-pooled client; Settings > General picks the GitHub download channel (automatic mirrors then GitHub, direct, or a typed mirror prefix) used for plugin archives and update installers; plugin HTTP calls share one keep-alive client; the stage draws its words supersampled at 60 fps while playing, with a finer glow and a measured-width cache, and drops its caches and soft layers when the stage or Now Playing is left or the window is minimized - done.

- M154: the new download channel and cover quality rows arrange their buttons above the text field so labels stay on one line - done.

- M155: focusing a settings text field selects what is in it, so typing a custom cover percentage or mirror prefix replaces the old value; the cover quality field accepts typed percentages like 65 and saves them - done.
