<img src="docs/icon.png" width="96" align="right" alt="BookShelf icon">

# BookShelf

**An ebook reader for your own book servers — Komga, Calibre-Web and any OPDS catalog — in the style of
Apple Books.** Books load on demand, reading progress syncs back to the server, downloads stay readable offline.

| Platform | Where | Status |
| --- | --- | --- |
| iPhone, iPad, iPod touch (iOS 15+), Mac (Catalyst) | [`apple/`](apple/) | done: SwiftUI, Liquid Glass on iOS 26 / macOS 26 |
| Rust core: model, Komga / Calibre-Web / OPDS / KOReader sync clients, library and sync rules | [`bookshelf-core/`](bookshelf-core/) | done, `cargo test` |
| Android (Jetpack Compose on the Rust core) | [`android/`](android/) | first version: browse, download, sync, open in a reader app |
| Linux (GTK 4 / libadwaita on the Rust core), Flatpak | [`linux/`](linux/) | first version: browse, download, sync, open in the system's reader |
| Windows (WinUI 3 on the Rust core) | [`windows/`](windows/) | first version: browse, download, sync, open in the system's reader |

Downloads for every platform are on the [releases page](https://github.com/d462r8hj/BookShelf/releases).

Languages: English and German.

## Features

- **Servers:** several Komga, Calibre-Web and OPDS 1.x servers side by side.
- **Reading Now, Library, Catalogs, Search** like Apple Books: shelves per server (Continue Reading, On Deck,
  Recently Added, Discover), series, collections and reading lists, search across all servers.
- **Formats:** EPUB, KEPUB, PDF, CBZ and TXT; MOBI, AZW and AZW3 converted on the device (libmobi);
  CBR and CB7 streamed page by page from Komga.
- **Reading progress:**
  - Komga: position (Readium locator) and the read flag, both ways.
  - Calibre-Web: the read flag through its web interface.
  - Any OPDS server: optional [KOReader sync](https://github.com/koreader/koreader-sync-server)
    (for example the one built into Calibre-Web-Automated), using KOReader's partial-MD5 fingerprint,
    so positions also match KOReader devices.
- **Downloads** per book, and **Delete All Local Files** in Settings (books, converted files, covers).
- **Reader (Apple):** themes (Original, Paper, Calm, Night), fonts, size, line spacing, justification,
  scrolling, table of contents; comics with right-to-left support.

## Architecture

The Rust core has no network stack of its own: each app passes in an `HttpTransport`
(URLSession on Apple, OkHttp on Android), so the core is pure Rust and builds for every target without
native TLS. Bindings come from [UniFFI](https://mozilla.github.io/uniffi-rs/).

On the desktop, [`bookshelf-desktop/`](bookshelf-desktop/) adds what the mobile apps do in their own
language: an HTTP transport (ureq with rustls), downloads, the server list, secrets, translations and a
JSON-over-C interface (`bs_call`) for the Windows app. The Linux app links it directly.

The Apple app still has its own Swift implementation of the clients; moving it onto the core is in
[BACKLOG.md](BACKLOG.md).

## Build

### Core

```bash
cargo test -p bookshelf-core
# talk to a real server over plain HTTP:
cargo run -p bookshelf-core --example smoke -- komga http://localhost:25600 user password
```

### Apple

Requirements: Xcode 26, [XcodeGen](https://github.com/yonaskolb/XcodeGen).

```bash
cd apple
xcodegen generate
open BookShelf.xcodeproj
```

Swift packages: [Readium swift-toolkit](https://github.com/readium/swift-toolkit) (BSD-3-Clause).

### Android

Requirements: JDK 17, Android SDK and NDK, Rust targets `aarch64-linux-android armv7-linux-androideabi
x86_64-linux-android`, `cargo install cargo-ndk`.

```bash
./build-android.sh            # Rust core → jniLibs, Kotlin bindings
cd android && gradle assembleDebug
```

GitHub Actions builds the APK on every push (`.github/workflows/ci.yml`, artifact `BookShelf-android`).

### Linux

Requirements: Rust, GTK 4.16+ and libadwaita 1.6+ development files.

```bash
cargo run --release --manifest-path linux/Cargo.toml
# Flatpak (GNOME 51 runtime):
flatpak-builder --user --install-deps-from=flathub --install build linux/flatpak/de.raphaelhenkel.BookShelf.yml
```

### Windows

Requirements: Rust (MSVC), .NET 8 SDK, Visual Studio Build Tools with the Windows SDK.

```powershell
cargo build --release -p bookshelf-desktop
cd windows\BookShelf
dotnet publish -c Release -r win-x64 -p:Platform=x64 -o ..\..\dist\BookShelf
```

The result is self-contained (Windows App SDK included); start `BookShelf.exe`.

## License

MIT, see [LICENSE](LICENSE). The vendored [libmobi](https://github.com/bfabiszewski/libmobi) in
`apple/Vendor/libmobi` is LGPL-3.0-or-later.
