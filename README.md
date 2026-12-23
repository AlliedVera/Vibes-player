<p align="center">
  <img src="assets/icon.png" width="112" alt="Vibes icon">
</p>

<h1 align="center">Vibes</h1>

<p align="center">
  A small, light music player for Windows and macOS, made to sit in a little window on your second monitor.
</p>

<p align="center">
  <a href="https://github.com/AlliedVera/Vibes-player/releases"><b>Download</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#using-it">Using it</a> ·
  <a href="#build-it-yourself">Build it yourself</a>
</p>

---

Vibes plays the music files you already have. There is no account, just your albums in a smooth coverflow, and internet radio when you want something else. It is a native app written in Rust, with no web browser running underneath.

## Features

- **Coverflow**: flick through your albums by cover, or switch to one big cover.
- **Library**: your albums as jewel cases on a shelf, spine-out on a rack, or lying flat in piles by letter. Click a case to flip it over to its song list.
- **Playlists**: drag albums and songs into playlists, reorder them, and play or shuffle them.
- **CUE sheets**: an album ripped as one file with a `.cue` beside it (`Album.flac` + `Album.cue`) shows up as its separate songs, and can be split into a file per song.
- **Multi-disc albums**: discs tagged "(Disc 1)", "(Disc 2)" or kept in `CD1`/`CD2` folders show as one album.
- **Library explorer**: see the music folders and files, and tidy them up into one naming pattern.
- **Visualiser**: fourteen styles that play with the album cover, in the player, in the tiny window or on the whole screen.
- **Internet radio**: a radio with a dial you turn, and a band of its own for the stations you save.
- **Four looks**: Glass, Midnight, 8-bit and Aero.
- **Mini player**: shrink it to just the album art. The controls appear when you hover. Making the normal window small does the same, and the rest comes back as you make it bigger.
- **Colours from the cover**: the background and buttons follow the album you are looking at.
- **Equalizer you can see**: drag 12 points over a live view of the music, and save a curve for a song, a whole album or a radio station.
- **Balance output**: moves the volume between songs so they sound equally loud.
- **Tag and artwork editor**: fix titles, artists and covers for one song or a whole album.
- **Quick search**: type a song, artist or album and pick it from the dropdown.
- **Several music folders**: add as many as you like and turn each one on or off.
- **Click the songs on a scanned case back**: Vibes reads the song titles printed on a back picture, and you click them where they are printed to play.
- **Backups**: export your settings and case art (or everything, songs included) to one file, and import it on another computer.
- **iPod**: copy the songs and playlists off an iPod Classic (or another iPod iTunes looks after), and send albums, playlists or the whole library onto it.
- **Media keys** (Windows): the play, pause and skip keys on your keyboard or headset, and the player Windows shows with its volume, work with your music and the radio.
- **Menu bar or tray icon**: play, pause and skip from the macOS menu bar or the Windows system tray.

## Download

For Windows 10 and 11 (64-bit). Get either file from the [Releases page](https://github.com/AlliedVera/Vibes-player/releases):

| File | Best for |
|---|---|
| `Vibes-x.y.z-setup.exe` | Most people. Installs without administrator rights, adds a Start menu entry, and comes with an uninstaller. |
| `Vibes-x.y.z-portable.exe` | USB sticks, or trying it out. Nothing to install: settings go in a `Vibes-data` folder next to it. Keep "portable" in the file name, that is what turns this on. |

The files are not code-signed, so Windows SmartScreen may show a warning the first time you run one.

## Using it

Vibes starts with your Windows Music folder. To add others, open the gear menu and choose **Options**.

### Playing music

- Click the centre cover to play or pause that album. Click a side cover to jump to it.
- Browse with the mouse wheel, by dragging, or with the arrow keys.
- The shuffle button (or **S**) goes through the whole library, the album that is playing, and off. The song that is on keeps playing; what comes after it changes.
- Vibes remembers the song you were on when you close it. Press play to carry on from the same place.
- **Sleep** next to the equalizer pauses the music at the end of the song that is on, or in 15 to 90 minutes. The music fades out over its last 20 seconds; the button shows the minutes left.
- Songs are read into memory as they play, and the next one is read in while this one plays, so music on a network share or a slow disk never stops to wait for it. A song that stops short of its end anyway (the share dropped out) carries on from where it stopped.
- With the installer, Vibes is offered under **Open with** for music files in Windows Explorer. A song opened that way plays in the mini player, or in the Vibes that is already open.
- The list button at the top shows or hides the songs. The one next to it picks what is shown above them: cover flow, one big cover, the mosaic or the visualiser. In a wider window each has a button of its own.

| Key | Action |
|---|---|
| Space | Play / pause |
| Left / Right | Browse albums, change the visualiser's style, or tune the radio |
| Enter | Play the selected album |
| Ctrl + Left / Right | Last or next song, or station (Cmd on a Mac) |
| Ctrl + F | Search |
| S | Shuffle: library, album, off |
| Up / Down | Volume |
| L | Library |
| M | Mosaic |
| V | Visualiser |
| F11 | Visualiser on the whole screen |
| R | Internet radio |
| F | Save the radio station, or take it off My FM |
| Esc | Clear the search, or close the equalizer or options |

### Visualiser

Press **V**, or pick it from the button next to the list button. The styles are Record, Skyline, Ripples, Tiles, Tunnel, Wave, Lights, Stars, Gallery (covers from all over your library), Cube, Kaleidoscope, Ridges, Shatter and Slices. Scroll over it, click near its left or right edge, or use the arrow keys to change the style. Double-click it (or press **F11**) to fill the screen; Esc goes back.

The button in its top right corner (or a right click) lists the styles. **Auto** there changes the style by itself: every 15 or 30 seconds, every minute, or with every song.

It works in the tiny window too: use the button at the top left of the cover, or right-click it.

### Internet radio

Click the radio button at the top, or press **R**. Your music pauses, and the player turns into a radio.

- Drag the dial, turn the knob or scroll to go through the stations. Let go and it settles on the nearest one and tunes in.
- **All stations** has the most popular stations, and you can search by name or pick a country and a kind of music. The star saves a station and gives it a frequency of its own.
- **My FM** has only the stations you saved, each at its frequency between 87.5 and 108 MHz. Click a frequency in the list to move a station.
- The curve you set in **EQ** can be saved for the station that is on, and comes back whenever you tune in to it.
- The static between stations can be turned off in **Options > Look**.

The list comes from [radio-browser.info](https://www.radio-browser.info), a free community directory. Vibes connects to it, and to the stations you tune in to, only when you open the radio. The equaliser, the visualiser and the tiny window work with the radio as well.

### Looks

**Options > Look**, or **Look** in the gear menu:

- **Glass**: see-through panels over the colours of the cover.
- **Midnight**: plain and black.
- **8-bit**: square corners, pixel letters and icons, and covers in big pixels (which you can turn off).
- **Aero**: glossy buttons, blue sky and green hills.

The buttons can take their colour from the cover, from the look, or be one you pick.

### Library and playlists

Click the bookshelf button at the top, or press **L**. Each view keeps its own window size. The window grows to fit, and moves back onto the screen if growing would push it past an edge.

- **Look** steps through Shelf, Spines and Stacks (right-click to go back). Stacks lays the cases flat, one pile per letter (or decade).
- **Sort** orders the albums by artist, album, year or recently added, with letter (or decade) dividers. The same menu reverses the order, turns on **Row per letter** (Shelf and Spines start each letter on a new row), and chooses whether CDs, cassettes and records get their own shelves.
- **Show** steps through all albums, CDs, cassettes and records.
- **Search** leaves only the albums that match, by album, artist or song. Esc clears it.
- Click a case and it comes forward and turns over. Click a song on the back to play it, or drag it onto the playlist. Drag the case itself to turn it round and look at its sides and front; let go and it settles on whichever side is nearer, and a click on the front turns it back over. Esc or a click outside puts it back.
- Open **Playlist** on the right and drag cases onto it. Drag songs inside it to reorder them, or drag one out of the panel to remove it. Double-click a song to play the playlist from there. The arrow at its top right, or the **Playlist** button, folds it away for more room.
- Use **+** and **...** to make, rename, clear or delete playlists.
- **Playlists** at the top opens a page of mixes Vibes makes for you, new every day: a Supermix of what you play most and more like it, On Repeat, Feel Good, Late Night Jazz, Chill, Energy Boost, Forgotten Favourites, Fresh in Your Library, Never Played, and mixes of the decades and genres you have most of. They are picked from your genres, years and plays, and from the tempo and key Vibes worked out. Your own playlists are on the same page. Each has a cover with its name on it. Open one for its songs, then Play, Shuffle, or click a song to start there. Save a mix as a playlist to keep today's songs, or **Edit** one of yours to change it beside the shelves.
- A click on a case can be followed straight away by a drag to turn it, even while it is still coming forward.
- In a narrow window, Look, Sort and Show fold into one **View** menu, and an open case's buttons fold into an **Album** menu. The library window doesn't get smaller than 640 x 480.
- Right-click a case (or use **Case art...** on its back) to give it your own front, spine and back. Choose, paste or drop any picture, then drag the box over the part you want. The box keeps the real shape of each part, so one scan of a tray card gives you both the back and the spine.
- With a back picture, the opened case shows that picture, and you click a song where it is printed to play it (or drag it onto the playlist). When you save a back picture, Vibes reads the song titles printed on it. Reading uses the system's own text recognition, so nothing is sent anywhere.
- Handwritten or fancy titles often can't be read. In **Case art > Songs**, pick a song and drag a box around it on the picture; Vibes moves on to the next one. Boxes you draw stay when the picture is read again. The same tab can show a song list over the picture instead.
- No picture of the back or spine? On the **Back** or **Spine** tab of **Case art**, pick one Vibes prints for you: Dark, Paper or Cover for the back, Black, Paper or Bands for the spine. A printed back's songs can be clicked and dragged straight away, with nothing to mark. A picture you add later takes its place.

#### Mosaic

The grid button next to the cover flow button (or **M**) shows every album cover at once, as many as fit, the rest a scroll away. Click a cover to see its songs, click it again to play it. The album that is playing has a small play mark.

When you browse away from the album that is playing, the cover flow (or mosaic) goes back to it after about three seconds without touching anything.

#### Getting closer

The pill in the bottom-right corner of the shelves zooms the library in and out (or hold Ctrl and scroll). Spine text grows with the spines, so close up the titles are easy to read. Double-click the slider to go back to the usual size.

#### Marking songs on the back

In Case art > Songs, scroll over the picture to zoom in on small print and right-drag to move around it. **Full window** (or F11) makes the editor fill the app for a bigger picture. For titles printed at a slant or round a circle, draw the box, then drag one of its corners to turn it (hold Shift for steps of 15°). For titles printed round a circle, drag the round handle above the box up or down to curve it; **Flatten** straightens it out again. Drag a side handle to resize a box, or the inside to move it; **Straighten** undoes the turn. **Delete** takes the chosen song's box away, and **Ctrl + Z** takes back the last change. On the opened case those songs are clicked along their turned boxes.

#### Dust and shrink-wrap

Albums you haven't listened to gather dust: a little after a week, more after three months and six months, and the most after a year. Playing any song from an album, for any length of time, wipes it clean. An album you've never played is still in its shrink-wrap, glossy and creased at the corners, until you first play it. Albums played before this came in start gathering dust from the day you update.

#### Library explorer

**Explorer** in the library's toolbar (or **Library explorer...** in the player's gear menu) shows the music folders as they are on disk: folders on the left, and on the right what is in the one you pick, with the song details Vibes found. Double-click a song to play it.

- **Tidy up...** renames and moves the folders and songs to one pattern. **Default structure** puts each album in a folder called `Artist - Album (Year)` and names each song `Title - Artist`. **Custom** lets you write your own, with `{artist}`, `{album}`, `{year}`, `{title}`, `{track}`, `{disc}`, `{albumartist}` and `{genre}`; a `/` makes a folder inside a folder. **Tidy up this folder...** does only the albums in the folder you picked.
- You see every change before anything moves. An album in a folder of its own is moved whole, with its pictures, booklet and rip log. Albums with more than one disc get `Disc 1`, `Disc 2` folders. Play counts, playlists, EQ and case art follow the songs. **Undo tidy-up** puts the last tidy-up back.
- **Split into N songs** appears for an album kept as one lossless file (FLAC, WAV or AIFF) with a CUE sheet. Each song is written to a FLAC file of its own, sample for sample the same, with its name, number and album filled in. The single file, the sheet and the log are kept in a `.original` folder next to the songs, which the library leaves out; delete it once you are happy.

#### CDs, cassettes and records

Each album can come on a **CD**, a **Cassette** or **Vinyl**. Pick one from **Comes on** when you right-click a case or in **Case art**. Every format is shown at its real size next to the others.

- **On the shelves:** each format gets its own labelled shelves: CDs first, then cassettes, then records. Records stand in bins, one per letter. Scroll over a bin of several records to flip through them; over a single record the wheel scrolls the shelves. In Spines, records stand spine-out like on a record shelf, and the last cassette in a run leans on the one next to it. Stacks makes a separate pile for each format.
- **Wear:** the more you play an album, the more it shows. Drag a CD sideways to turn it over and see scratches on its shiny side. Records get scuffs, dust and spindle marks on each side they're played on. A cassette's label yellows, smudges and starts to peel.
- **Play counts:** the plain song list on the back shows how many times each song was played. **Song list** / **Back picture** on the back switches between that list and the printed picture. A song counts once half of it (or 4 minutes) has been heard.
- **Old albums** from before 1983, when CDs came out, start as vinyl. **Comes on** still changes it.
- **Stats** in Settings shows time played, your top 5, 10 or 15 songs, albums and artists, and numbers about your library, such as how many albums have full case art or none.
- **File check** (Settings) plays every song from start to end, without sound, and lists the albums with damaged files: songs that stop or skip part way, crackle, or were cut short when copied. FLAC files are also checked against the checksum stored in them, and Dolby files with Vibes's own decoder. Nothing is changed, and what was found is kept, so later checks only look at new or changed files. The spinner by the album count says what is being worked on in the background.
- **Find album details online** (right-click a case, or the gear menu in the player) searches Deezer's music catalogue, which answers in a moment, and shows matching albums with their covers. The best match is picked for you; pick another if it is wrong, tick what to use, and Vibes writes the album name, artist and year (when the album first came out) into the music files. Song names and numbers change only if **Change song names** is ticked, and only for songs that are clearly the same song. Meanwhile MusicBrainz is asked about the same edition (by its barcode) for its back cover, spine, disc or record label and booklet pages from the Cover Art Archive, and the year it first came out; if Deezer has nothing, MusicBrainz is searched instead. The pictures and the format it comes on are kept in Vibes's data folder. A back cover found online is read straight away, so its songs can be clicked on the case, and turned over if it was scanned upside down; a photo of a whole record is cut down to its label. Every saved spine is read both ways round and turned, if need be, so all spines read the same way (left to right on cases lying in a pile); **Turn upside down** in the case art window overrides it. **Undo online details** (right-click the case) puts everything back as it was.
- **Albums with missing details** (Settings > Playback): albums with no tags, no year or no cover can be looked up in the background. **Suggest** (the default) offers what it found under **Found online** in the library toolbar, a list where each album can be used, looked at or turned down, or all at once. **Fill in by itself** fills only the gaps when the match is sure (same name and artist), back covers included when the edition has as many songs. A small spinner by the toolbar shows when it is working. **Off** only looks albums up when you ask.
- **Updates:** Vibes checks the project's GitHub releases at most once a day (Settings > About). An **Update** button appears when there is a newer version. The installed copy runs the new setup quietly and starts again; the portable exe replaces itself. Releases need files named like `Vibes-0.2.0-setup.exe` and `Vibes-0.2.0-portable.exe`.
- **Show** (in the library toolbar) picks All, CDs, Cassettes or Records. With All you can also choose **All together, records behind the CDs**, which mixes the formats on the same shelves.
- **CD:** click the left half of the front to open the case. The disc sits in the tray and the first page of the booklet is inside the lid; click it to read the rest. Click the disc to play it. An album with several discs shows CD 1, CD 2 and so on.
- **Cassette:** click the left half of the front, or **Take the tape out** on the back. The tape comes out with its songs underneath. Click it to play that side, or drag it sideways to turn it to the other side.
- **Vinyl:** click the front, or **Take the record out** on the back. One or two records slide out of the sleeve. Click one to play its side, or drag it sideways to turn it over. Sides run A, B, C, D. Without disc tags, long albums are split across more records.
- With no picture of the disc, tape or record label, Vibes prints one from the album's name, artist and colours. To use your own, add it in **Case art > Disc / Tape / Record**.
- **Booklet:** in **Case art > Booklet**, add scanned pages or drop them on the window. **Booklet** on the back of the case or inside the lid opens them like a real booklet: use the arrow keys or click a page to turn it. A PDF opens in your PDF viewer.

#### Tempo, key and form

Vibes goes through your library by itself, listening to one song after another in the background, with the song that is playing first. To have an album done sooner, right-click a case or a song and choose **Find tempo, key and form**. To turn it off, untick **Find the tempo and key of every song** in Settings; then only the playing song is checked. When the song list is wide enough, it shows the result as "120 BPM · Am", and so do the song list and the made-up backs on a case in the library. Hover over it for the form, for example A B A C A. These are estimates from listening to the audio. They are often right for steady pop and rock and can be off for free-tempo or changing music. Each song is done once: results are kept in `analysis.json` in the data folder, and songs are known by their title, size and length, so they still count when the music or the data folder moves, or on another computer.

#### Files without tags

A song with no tags is named from its file. For example, `03 - Artist - Title.mp3` gives track 3, the artist and the title, and `1-07 Title` gives disc 1, track 7. Add or change tags any time from **Tags and artwork**.

No music yet? **Options > Folders > Load demo library** makes 24 made-up albums with short tunes to try it with.

### Mini player

Click the arrows button at the top right. Hover over the cover for the controls, drag it to move the window, and drag an edge to resize it. The speaker button opens the volume slider, or you can scroll over the button.

### Equalizer

Click **EQ**. It opens where the album art is.

- Drag a point up or down to change the level, and left or right to change the frequency. Double-click a point to reset it.
- The thin line is the original song. The solid area is what you hear after the equalizer.
- **Save for song** and **Save for album** bring the curve back automatically. A song's curve is used before its album's, and an album's before the default.

### Tags and artwork

Right-click a cover or a song, or use the gear menu.

- Choose **This song** or **Whole album**. Only the fields you change are written to your files.
- For new artwork, choose an image, paste one, or drop it on the window.

### Balance output

Turn it on in the gear menu. Vibes measures each song and moves the volume slider when the song changes. If you move the slider yourself, that becomes the new level. A very quiet song can't go past 100%, so leave some room on the slider.

## Supported files

MP3, FLAC, WAV, OGG Vorbis, M4A / MP4 / AAC (including Apple Lossless), AIFF, CAF, and MKA / WebM audio. On a Mac, anything else macOS itself can play (AAC inside CAF, for one) is handed to macOS to decode.

Folders that belong to apps, such as Logic and GarageBand sound libraries or app bundles, are skipped when scanning.

Dolby Digital and Dolby Digital Plus in M4A / MP4 play too, including Dolby Atmos music. Vibes plays the 5.1 mix inside them, mixed down to stereo; the Atmos height and object sound needs Dolby's own decoder. Copy-protected files won't play.

## Where settings are kept

Everything Vibes keeps (settings, EQ curves, playlists, case art, booklets, play counts and wear) is in one data folder. By default that is:

- **Windows, installed:** `%APPDATA%\Vibes`. The uninstaller asks whether to delete it.
- **macOS:** `~/Library/Application Support/Vibes`.
- **Portable:** the `Vibes-data` folder next to the exe.

You can keep it anywhere else, such as a server, a synced folder or a USB stick: **Options > Data > Change folder...**. Pick a place and a `VibesData` folder is made there with everything copied into it (the old folder stays as a spare copy); pick a folder that already has Vibes data and Vibes uses that instead. Vibes restarts to switch. A newer Vibes on the same computer finds the folder by itself. On another computer, point Vibes at the same `VibesData` folder once and it carries on with the same cases, plays and wear; the music has to be reachable by the same path there (the same drive letter, or `\\server\Music`). Don't run two copies on the same folder at once: the last one to close wins. With a fresh copy that has no music yet, choose it once (**Use data from an earlier Vibes...** in the empty library does the same). The uninstaller never touches a folder you chose.

**Options > Data** also makes backups. **Export** saves either the settings and case art, or everything with the songs, into one `.zip`. **Import** reads such a file and asks where to put the songs before changing anything. Paths in playlists and EQ settings are updated to the new place, and this computer's window sizes are kept.

To put Vibes in the menu bar (macOS) or the system tray (Windows), turn it on in **Options > Window**.

Your music is only changed when you save something in the tag and artwork editor.

### iPod

Plug in an iPod Classic, or another iPod that iTunes looks after, and open **Options > Data**.

- **Copy songs from the iPod** copies the songs that aren't in your library yet into folders by artist and album, and can bring the iPod's playlists too.
- **Send to the iPod** sends the whole library or a playlist. To send one album, right-click it in the library and pick **Send to iPod**. Songs already on the iPod are skipped. Vibes shows what it will do before it does it.
- The iPod plays MP3, AAC, Apple Lossless, WAV and AIFF. FLAC, Ogg and other files can't be sent.
- Vibes adds songs to the iPod's music list the way iTunes does, including the checksum newer iPods check. A copy of the old list is kept in the data folder, under `iPod backups`.
- Eject the iPod before unplugging it. If iTunes syncs it later, iTunes may take the songs Vibes added off again.
- Songs sent from Vibes have no cover on the iPod yet.

## Build it yourself

You need [Rust](https://rustup.rs). On Windows you also need the Visual Studio C++ build tools.

```powershell
git clone https://github.com/AlliedVera/Vibes-player.git
cd Vibes-player
cargo build --release
```

The result is `target\release\vibes.exe` on Windows and `target/release/vibes` on macOS.

To make the portable exe and the installer, also install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run `.\release.ps1`. Both end up in `dist`.

While developing, set the environment variable `VIBES_PROFILE=test` to keep your real settings separate. You can also pass music folders on the command line: `vibes.exe D:\Music E:\More`.

A few more variables help with testing: `VIBES_DEMO=1` loads the demo library, `VIBES_VIEW=3` starts in the library, `VIBES_LIB_MODE=0|1|2` picks shelf, spines or stacks, `VIBES_LIB_SORT=0|1|2|3` picks the sort, `VIBES_TRAY=1` turns on the tray icon, `VIBES_EXPORT=file.zip` (with `VIBES_EXPORT_SONGS=1`) and `VIBES_IMPORT=file.zip VIBES_IMPORT_DEST=folder` run a backup or import, `VIBES_LIB_DESC=1` reverses it, `VIBES_LIB_ROWS=1` turns on a row per letter, `VIBES_SETLIST=1` opens the setlist, `VIBES_IPOD=folder` treats a folder as a plugged-in iPod and `VIBES_IPOD_DO=copy|send-all|send-album=n|send-list=n` (with `plan:` in front, only shows the plan) tries the iPod part, and `VIBES_ART_SRC=picture` opens the case artwork editor on the first album (add `VIBES_ART_SAVE=1` to save all three parts). `VIBES_SHOT=shot.png` saves a picture of the window after `VIBES_SHOT_DELAY` seconds (4 by default) and quits.

Made with [egui](https://github.com/emilk/egui), [rodio](https://github.com/RustAudio/rodio), [Symphonia](https://github.com/pdeljanov/Symphonia), [lofty](https://github.com/Serial-ATA/lofty-rs) and [filmcraft-ac3](https://crates.io/crates/filmcraft-ac3).
