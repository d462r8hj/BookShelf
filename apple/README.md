# BookShelf for Apple platforms

SwiftUI app for iPhone, iPad, iPod touch (iOS 15+) and Mac (Catalyst). Generated with XcodeGen:

```bash
xcodegen generate && open BookShelf.xcodeproj
```

- `BookShelf/Clients` – Komga, Calibre-Web, OPDS and KOReader sync
- `BookShelf/Reader` – Readium navigator (EPUB, converted MOBI), PDFKit, comic reader
- `BookShelf/Services` – library, downloads, sync, MOBI conversion
- `BookShelf/Resources/Localizable.xcstrings` – English and German
- `MobiKit` + `Vendor/libmobi` – MOBI/AZW3 → EPUB (LGPL-3.0-or-later)

For simulator tests, `-addServer "komga|Name|http://host:25600|user|password"` sets up a server at launch
(Debug builds only).
