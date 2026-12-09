# Building Mapache

This page covers building Mapache from source. If you just want to use
it, download a prebuilt release instead — see
[Getting started](guide/getting-started.md).

Mapache is built with Cargo and requires **Rust 1.95 or later** (Rust
edition 2024; the libraries it uses need 1.95). All assets (fonts,
icons, presets, styles) are embedded into the binary, so the editor is
a single executable.

## Run

```sh
cargo run --release -p mapache-app -- path/to/file.osm.pbf     # the editor
cargo run --release -p mapache-cli -- actions                  # list every action
```

Always use `--release` for real data. Mapache opens `.osm`, `.osm.bz2` and
`.osm.pbf`.

## macOS app

```sh
scripts/bundle-macos.sh             # target/dist/Mapache.app
scripts/bundle-macos.sh --install   # …and copy it to /Applications
scripts/bundle-macos.sh --quick     # the release profile, faster to build
scripts/bundle-macos.sh --target x86_64-apple-darwin   # Intel, from Apple silicon
```

The app is signed ad hoc: on another Mac, open it the first time with
right-click → Open. Finder then opens `.osm`, `.osm.pbf`, and `.osc`
files with Mapache. Note that `scripts/bundle-macos.sh` generates the
bundled third-party licenses file, so it requires `cargo-about` (see
[Licenses file](#licenses-file) below).

## Linux and Windows

```sh
cargo build --release -p mapache-app -p mapache-cli
```

This builds `mapache` and `mapache-cli` (`.exe` on Windows). Official
release builds use `--profile dist` instead (fully optimized and
stripped — smaller and faster to validate, though slower to compile),
writing binaries to `target/dist/`.

On Linux (Debian/Ubuntu), install the X11, Wayland, xkb, and udev
development packages first:

```sh
sudo apt install libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libgl1-mesa-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libudev-dev pkg-config
```

Settings are stored in `%APPDATA%\Mapache` on Windows and
`~/.config/mapache` on Linux.

The repository's Build workflow (**Actions → Build → Run workflow**)
builds the app for Linux, Windows, or macOS (x86_64 and arm64); it runs
only when triggered manually.

## OAuth client IDs

Signing in requires an OAuth 2 client ID registered on each server. The
build reads them from `MAPACHE_OSM_CLIENT_ID_LIVE`,
`MAPACHE_OSM_CLIENT_ID_DEV`, and (for the OpenGeofiction module)
`MAPACHE_OSM_CLIENT_ID_OGF`. A build compiled without a server's client
ID cannot sign in to that server. Set them in the environment or in an
untracked `.cargo/config.toml`:

```toml
[env]
MAPACHE_OSM_CLIENT_ID_LIVE = "…"
MAPACHE_OSM_CLIENT_ID_DEV = "…"
MAPACHE_OSM_CLIENT_ID_OGF = "…"
```

To register your own client ID on each server (including
opengeofiction.net), open **My Settings → OAuth 2 applications →
Register** with:

- **Redirect URI**: `http://127.0.0.1:8765/callback`
- **Confidential application**: unchecked (public client)
- **Permissions**: *read user preferences*, *modify the map*, *modify notes*, and *comment on changesets*

## Mapillary token

Mapillary photos need a client token. The build reads one from
`MAPACHE_MAPILLARY_TOKEN` (in the environment or in the untracked
`.cargo/config.toml`, as above), and the app uses it unless the user
gives one of their own in **Settings > Services**. A build compiled
without it asks the user for a token. To get one, register an app at
mapillary.com > Developers.

## Contact in the User-Agent

Set `MAPACHE_CONTACT` when building to include a contact URL or email
address for whoever distributes that build:

```sh
MAPACHE_CONTACT=https://example.org/mapache cargo build --release -p mapache-app
```

The OSM API and Nominatim ask for a contact in the User-Agent, and
Wikidata grants higher rate limits when one is present.

## Licenses file

`scripts/third-party-licenses.sh` writes `target/THIRD-PARTY-LICENSES.txt`
by default (pass a custom output path as the first argument), which the
macOS bundle and the Linux and Windows releases ship. It requires
`cargo-about` (`cargo install cargo-about --locked --features cli`) and
stops if any crate's license is not allowed in `about.toml`.
