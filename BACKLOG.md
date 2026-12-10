# Backlog

State after milestone 1 (December 2026): the Apple app is complete for daily use (iOS 15 to 26, Mac Catalyst),
the Rust core implements every server protocol, and the Android app browses, downloads and syncs on top of it.

## Android

- **Built-in reader.** Today a downloaded book opens in another app (`ACTION_VIEW`), so reading positions are
  only pulled from the server, not pushed. Next: [Readium Kotlin toolkit](https://github.com/readium/kotlin-toolkit)
  for EPUB and PDF with `BookLibrary.updatePosition` / `ServerClient.pushProgress`, the same way the Apple reader does.
- **Comics:** CBZ pages and Komga page streaming (`ServerClient.pageUrls`) in a pager with right-to-left support.
- **MOBI / AZW3:** convert with libmobi through the NDK (the Apple app's `Conversion.swift` is the reference).
- Retry pending positions (`BookLibrary.pendingSync`) with WorkManager when the network returns.
- Release signing with a real key, Play Store / F-Droid metadata.

## Apple

- **Move onto the Rust core.** Build an XCFramework with `uniffi-bindgen-swift` (see IronNote's
  `build-xcframework.sh`), implement `HttpTransport` with URLSession and replace `KomgaClient`,
  `OPDSClient`, `CalibreWebClient`, `KOSyncClient`, `LibraryStore` and `ServerStore`. Keep the stored
  `library.json` readable (same field names) or migrate it once.
- CBR / CB7 without Komga (needs an unrar / 7z decoder).
- Highlights and notes.

## Core

- OPDS 2.0 (JSON) feeds.
- Komga KOReader sync endpoint (`/koreader`) as an alternative to R2 progression.
- Async API (UniFFI async) instead of blocking calls.
