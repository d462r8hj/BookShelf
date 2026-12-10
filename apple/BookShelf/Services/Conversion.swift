import Foundation
import ReadiumZIPFoundation

/// Turns formats Readium cannot open (MOBI, AZW, AZW3, TXT) into EPUB, next to the source file.
enum Conversion {
  static func epub(for source: URL) async throws -> URL {
    let ext = source.pathExtension.lowercased()
    guard ["mobi", "azw", "azw3", "prc", "txt"].contains(ext) else { return source }
    let target = source.deletingLastPathComponent().appendingPathComponent("converted.epub")
    if FileManager.default.fileExists(atPath: target.path) { return target }
    try await Task.detached(priority: .userInitiated) {
      let work = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
      try FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
      defer { try? FileManager.default.removeItem(at: work) }
      if ext == "txt" {
        try writeTextEPUB(from: source, into: work)
      } else {
        var error = [CChar](repeating: 0, count: 512)
        let result = mobikit_export_epub(source.path, work.path, &error, error.count)
        if result != 0 {
          throw AppError(String(cString: error))
        }
        markLegacyMarkupAsHTML(in: work.appendingPathComponent("OEBPS"))
      }
      try await zipEPUB(folder: work, to: target)
    }.value
    return target
  }

  /// Old MOBI files (before KF8) contain HTML that is not valid XHTML, such as
  /// `<mbp:pagebreak/>`. Declared as XHTML, WebKit would show only an XML error.
  /// Such parts are declared as `text/html` in the OPF, so they are parsed leniently.
  private static func markLegacyMarkupAsHTML(in folder: URL) {
    let opfURL = folder.appendingPathComponent("content.opf")
    guard var opf = try? String(contentsOf: opfURL, encoding: .utf8) else { return }
    let files = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
    var changed = false
    for name in files where name.hasSuffix(".html") || name.hasSuffix(".xhtml") {
      guard let data = try? Data(contentsOf: folder.appendingPathComponent(name)) else { continue }
      // Foundation's XMLParser accepts undeclared prefixes such as `mbp:`, WebKit does not.
      let usesMobiTags = data.range(of: Data("<mbp:".utf8)) != nil
      let parser = XMLParser(data: data)
      parser.shouldResolveExternalEntities = false
      if !usesMobiTags && parser.parse() { continue }
      addCharsetIfMissing(to: folder.appendingPathComponent(name), data: data)
      let pattern = "(href=\"\(NSRegularExpression.escapedPattern(for: name))\"[^>]*?media-type=\")application/xhtml\\+xml\""
      let reversed = "(media-type=\")application/xhtml\\+xml(\"[^>]*?href=\"\(NSRegularExpression.escapedPattern(for: name))\")"
      for (regex, template) in [(pattern, "$1text/html\""), (reversed, "$1text/html$2")] {
        guard let expression = try? NSRegularExpression(pattern: regex) else { continue }
        let range = NSRange(opf.startIndex..., in: opf)
        let replaced = expression.stringByReplacingMatches(in: opf, range: range, withTemplate: template)
        if replaced != opf { opf = replaced; changed = true }
      }
    }
    if changed { try? opf.write(to: opfURL, atomically: true, encoding: .utf8) }
  }

  /// Parsed as HTML, a file without a charset declaration would be read as Latin-1.
  private static func addCharsetIfMissing(to url: URL, data: Data) {
    guard var html = String(data: data, encoding: .utf8),
      html.range(of: "charset", options: .caseInsensitive) == nil
    else { return }
    let meta = "<meta charset=\"utf-8\"/>"
    if let head = html.range(of: "<head>", options: .caseInsensitive) {
      html.insert(contentsOf: meta, at: head.upperBound)
    } else if let tag = html.range(of: "<html[^>]*>", options: [.regularExpression, .caseInsensitive]) {
      html.insert(contentsOf: "<head>\(meta)</head>", at: tag.upperBound)
    } else {
      html = meta + html
    }
    try? html.write(to: url, atomically: true, encoding: .utf8)
  }

  private static func zipEPUB(folder: URL, to target: URL) async throws {
    let temp = target.deletingLastPathComponent().appendingPathComponent("converting.epub")
    try? FileManager.default.removeItem(at: temp)
    let archive = try await Archive(url: temp, accessMode: .create)
    // "mimetype" must come first and uncompressed.
    try await archive.addEntry(with: "mimetype", relativeTo: folder, compressionMethod: .none)
    let enumerator = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: [.isDirectoryKey])
    var paths: [String] = []
    while let url = enumerator?.nextObject() as? URL {
      guard (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) != true else { continue }
      let relative = String(url.standardizedFileURL.path.dropFirst(folder.standardizedFileURL.path.count + 1))
      if relative != "mimetype" { paths.append(relative) }
    }
    for path in paths.sorted() {
      try await archive.addEntry(with: path, relativeTo: folder, compressionMethod: .deflate)
    }
    try? FileManager.default.removeItem(at: target)
    try FileManager.default.moveItem(at: temp, to: target)
  }

  private static func escape(_ text: String) -> String {
    text.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;").replacingOccurrences(of: ">", with: "&gt;")
  }

  private static func writeTextEPUB(from source: URL, into folder: URL) throws {
    let data = try Data(contentsOf: source)
    let text = String(data: data, encoding: .utf8) ?? String(data: data, encoding: .isoLatin1) ?? ""
    let title = escape(source.deletingPathExtension().lastPathComponent)
    let paragraphs = text.replacingOccurrences(of: "\r\n", with: "\n")
      .components(separatedBy: "\n\n")
      .map { "<p>\(escape($0).replacingOccurrences(of: "\n", with: "<br/>"))</p>" }
      .joined(separator: "\n")
    let fm = FileManager.default
    try fm.createDirectory(at: folder.appendingPathComponent("META-INF"), withIntermediateDirectories: true)
    try fm.createDirectory(at: folder.appendingPathComponent("OEBPS"), withIntermediateDirectories: true)
    try "application/epub+zip".write(to: folder.appendingPathComponent("mimetype"), atomically: true, encoding: .ascii)
    try """
      <?xml version="1.0" encoding="UTF-8"?>
      <container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
        <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
      </container>
      """.write(to: folder.appendingPathComponent("META-INF/container.xml"), atomically: true, encoding: .utf8)
    try """
      <?xml version="1.0" encoding="UTF-8"?>
      <package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
        <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
          <dc:identifier id="id">\(UUID().uuidString)</dc:identifier>
          <dc:title>\(title)</dc:title>
          <dc:language>de</dc:language>
          <meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>
        </metadata>
        <manifest>
          <item id="text" href="text.xhtml" media-type="application/xhtml+xml"/>
          <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
        </manifest>
        <spine><itemref idref="text"/></spine>
      </package>
      """.write(to: folder.appendingPathComponent("OEBPS/content.opf"), atomically: true, encoding: .utf8)
    try """
      <?xml version="1.0" encoding="UTF-8"?>
      <html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>\(title)</title></head>
      <body><nav epub:type="toc"><ol><li><a href="text.xhtml">\(title)</a></li></ol></nav></body></html>
      """.write(to: folder.appendingPathComponent("OEBPS/nav.xhtml"), atomically: true, encoding: .utf8)
    try """
      <?xml version="1.0" encoding="UTF-8"?>
      <html xmlns="http://www.w3.org/1999/xhtml"><head><title>\(title)</title></head>
      <body>\(paragraphs)</body></html>
      """.write(to: folder.appendingPathComponent("OEBPS/text.xhtml"), atomically: true, encoding: .utf8)
  }
}
