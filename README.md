# MarkMotion

Animates an existing logo from its SVG: the dot of an i drops into the slit of a ring-shaped
letter, rolls through it or spins inside it, and leaves. Everything is measured from the file
and computed with physics, so the same settings always give the same frames.

## The app

```
cargo run --release -p markmotion          # the window
cargo run --release -p markmotion -- mcp   # the MCP server, over stdio, no window
```

A project is a folder under `~/Library/Application Support/MarkMotion/projects` (set
`MARKMOTION_HOME` to put them elsewhere, as the tests do): `source.svg`, a copy of the imported
logo that is never changed; `project.json`, its shape adjustments and versions;
`keyframes/` and `renders/`. The window and the MCP server share these files.

The MCP tools: list_projects, import_svg, get_geometry, edit_shape, set_motion,
preview_keyframes, render, render_status, export, duplicate_version. A render needs the
version's current settings to have been previewed first; a version with a finished render is
locked and is duplicated to try a variant. Video and GIF need ffmpeg, downloaded on the first render as PolishCast does: the build
pinned in `crates/render/src/tools.pins`, checked against its SHA-256, into the app's
`tools` folder (`scripts/pin-tools.sh` moves the pin). An ffmpeg installed on the system
stands in when the download can't be made.

Every version is also an item in the media library the Mayorana apps share (app
`markmotion`): polishing until rendered, then ready with its MP4s, GIFs and keyframe sheet, so
PublishKit can queue it. The server serves the library's tools too (list_media, plan_media,
fulfil_plan…). `MAYORANA_LIBRARY` moves the library elsewhere, for tests.

## The command line

```
target/release/markmotion-cli analyze logo.svg
target/release/markmotion-cli render logo.svg --variant spin --color fill --out logo.mp4
target/release/markmotion-cli render logo.svg --sheet 12 --out check.png
```

Options: `--variant roll|spin`, `--color none|blend|fill`, `--theme light|dark`,
`--width PX`, `--fps N`, `--aspect 16:9`, `--loops N`, `--slit-angle DEG` (for a logo with no
slit drawn), `--ring OUTER:INNER` (the spin's ring, set by hand).

## What a logo needs

Shapes as `<path>` (outline text first), a small round mark sitting just above a taller shape
(the dot), and a ring in another colour or a closed letter near it.

`tests/logos` holds the reference logos; `cargo test` checks that every variant computes and
that the dot never overlaps the ring.

## Icon and installers

`crates/app/assets/icon.svg` is the one source of the icon; `scripts/icons.sh` renders the
PNGs, `icon.ico` and the macOS `.icns` from it (needs `rsvg-convert`).

- macOS: `scripts/package-macos.sh` builds `dist/MarkMotion.app` and
  `dist/markmotion-macos-<arch>.dmg`. Unsigned by default (ad hoc, runs on this Mac only);
  with `SIGNING_IDENTITY` it signs with the hardened runtime, and with `APP_STORE_KEY_ID`,
  `APP_STORE_ISSUER_ID` and `APP_STORE_KEY_PATH` it notarizes and staples.
- Windows, after `cargo build --release` on Windows:
  `iscc /DMyAppVersion=X.Y.Z installer\installer.iss` gives `dist\markmotion-setup.exe`
  (per user, no admin prompt), and
  `wix build installer\markmotion.wxs -ext WixToolset.Util.wixext -arch x64 -d Version=X.Y.Z -o dist\markmotion.msi`
  the package for IT departments.

Never change the bundle identifier (`ch.mayorana.markmotion`), the Inno `AppId` or the WiX
`UpgradeCode`: they are how an update finds the version it replaces. 
## Releases

`scripts/release.sh` bumps the version, dates the `[Unreleased]` notes in
CHANGELOG.md and pushes the `v*` tag (`--dry-run` shows the plan first). The tag
starts `.github/workflows/release.yml`, which builds the signed and notarized .dmg
with `scripts/package-macos.sh`, the signed .exe and .msi, and publishes them with
`latest.json` and `releases.json` to `mayorana.ch/downloads/markmotion/{<tag>,latest}/`.
It needs the same secrets as the other desktop apps: the 7 macOS signing ones, the
6 Windows ones and `DIST_SSH_*`. Without the macOS ones, the release ships Windows
only. Pull requests run the shared checks from desktop-kit (`.github/workflows/ci.yml`).

## MarkMotion Pro

The free version renders 5 different versions to MP4 and GIF; rendering one of them again is
free, and importing, measuring and previewing keyframes are never limited. Pro renders every
version, as PolishCast Pro exports every take. It comes with a monthly plan on mayorana.ch.

The licence is desktop-kit's, shared by every Mayorana app: a licence number pasted in any of
them makes MarkMotion Pro too when its plan lists the product id `markmotion` (or `*`). It is
checked with api0 when the window opens and when the MCP server starts, then daily; the last
answer holds offline. The renders counted so far are in `rendered.json`, beside the projects.

## Licence

Source-available under the [PolyForm Noncommercial License 1.0.0](LICENSE), like PolishCast
and TrackCut. Source: <https://github.com/bennekrouf/markmotion>.

- **Free** for personal use, learning, research and hobby projects, and for
  charities, schools, universities and government institutions.
- **Commercial use requires a licence**, including a solo consultant using it
  on client work, and an employee using it at their job. That licence is
  [MarkMotion Pro](https://mayorana.ch/en/apps/markmotion), bought on
  MarkMotion's page; it also lifts the free version's limit of 5 rendered
  versions.

This is deliberately not an OSI-approved open source licence: the source is
public and readable, but companies using it for work buy MarkMotion Pro.

The name, logo and icons are trademarks and are not covered by that licence:
fork it and rebrand it. See [TRADEMARK.md](TRADEMARK.md).
