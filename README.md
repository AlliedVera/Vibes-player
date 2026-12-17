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

Vibes plays the music files you already have. There is no account and no streaming, just your albums in a smooth coverflow. It is a native app written in Rust, with no web browser running underneath.

## Features

- **Coverflow**: flick through your albums by cover, or switch to one big cover.
- **Library**: your albums as jewel cases on a shelf, spine-out on a rack, or on a turning carousel. Click a case to flip it over to its song list.
- **Setlists**: drag albums and songs into setlists, reorder them, and play or shuffle them.
- **Mini player**: shrink it to just the album art. The controls appear when you hover.
- **Colours from the cover**: the background and buttons follow the album you are looking at.
- **Equalizer you can see**: drag 12 points over a live view of the music, and save a curve for a song or a whole album.
- **Balance output**: moves the volume between songs so they sound equally loud.
- **Tag and artwork editor**: fix titles, artists and covers for one song or a whole album.
- **Quick search**: type a song, artist or album and pick it from the dropdown.
- **Several music folders**: add as many as you like and turn each one on or off.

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
- **List** shows or hides the songs, and the square button switches to one big cover.

| Key | Action |
|---|---|
| Space | Play / pause |
| Left / Right | Browse albums |
| Enter | Play the selected album |
| Up / Down | Volume |
| Esc | Clear the search, or close the equalizer or options |

### Library and setlists

Click the bookshelf button at the top, or press **L**. The window grows to fit.

- **Shelf**, **Spines** and **Carousel** change how the albums are shown. **Sort** orders them by artist, album, year or recently added, with letter (or decade) dividers.
- Click a case and it comes forward and turns over. Click a song on the back to play it, or drag it onto the setlist. Esc or a click outside puts it back.
- Open **Setlist** on the right and drag cases onto it. Drag songs inside it to reorder them, or drag one out of the panel to remove it. Double-click a song to play the setlist from there.
- Use **+** and **...** to make, rename, clear or delete setlists.
- Right-click a case (or use **Case art...** on its back) to give it your own front, spine and back. Choose, paste or drop any picture, then drag the box over the part you want. The box keeps the real shape of each part, so one scan of a tray card gives you both the back and the spine.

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

MP3, FLAC, WAV, OGG Vorbis, M4A / MP4 / AAC (including Apple Lossless), AIFF, and MKA / WebM audio.

Dolby Atmos (E-AC-3) and copy-protected files won't play.

## Where settings are kept

- **Installed:** `%APPDATA%\Vibes`. The uninstaller asks whether to delete it.
- **Portable:** the `Vibes-data` folder next to the exe.

Your music is only changed when you save something in the tag and artwork editor.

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

A few more variables help with testing: `VIBES_DEMO=1` loads the demo library, `VIBES_VIEW=3` starts in the library, `VIBES_LIB_MODE=0|1|2` picks shelf, spines or carousel, `VIBES_SETLIST=1` opens the setlist, and `VIBES_ART_SRC=picture` opens the case artwork editor on the first album (add `VIBES_ART_SAVE=1` to save all three parts). `VIBES_SHOT=shot.png` saves a picture of the window after `VIBES_SHOT_DELAY` seconds (4 by default) and quits.

Made with [egui](https://github.com/emilk/egui), [rodio](https://github.com/RustAudio/rodio), [Symphonia](https://github.com/pdeljanov/Symphonia) and [lofty](https://github.com/Serial-ATA/lofty-rs).
