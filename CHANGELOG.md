# Changelog

What changed in each release of **MarkMotion**, the app that animates a logo from
its SVG: the dot of an i falls under gravity, rolls through a slit or spins in the
ring of the letter beside it, and comes out, rendered to MP4 and GIF.

The public version of this page, with the download for each release, lives at
<https://mayorana.ch/en/apps/markmotion/releases>. It is generated from this file
by `scripts/changelog_to_json.py`, so this file is the only place a release note
is written.

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Versioning: [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.0.5] - 2026-12-24

### Changed

- Build and packaging only — no user-visible change.

## [0.0.4] - 2026-12-19

### Fixed

- The download page can now open MarkMotion's files: 0.0.3 was uploaded, but
  into a folder the web server was not allowed to read.

## [0.0.3] - 2026-12-18

### Fixed

- The first download of MarkMotion is now actually published: 0.0.2 was built
  and signed but never reached the download page, because its release could
  not create MarkMotion's folder on the download server.

## [0.0.2] - 2026-12-18

### Added

- MarkMotion: import a logo's SVG, measure the dot and the ring letter, preview the
  keyframes on one sheet, and render each version to MP4 and GIF, light and dark,
  16:9 or square.
- An MCP server, so Claude can import, measure, preview and render.
- Every version in the media library PolishCast, TrackCut and PublishKit share.
- ffmpeg downloaded on the first render and checked against its pinned checksum.
- Free: 5 different versions rendered. MarkMotion Pro, with an api0 plan, renders
  every version.
- Installers for macOS (.dmg) and Windows (.exe and .msi).
