import Foundation

/// Minimal OPDS 1.x (Atom) feed parser.
struct OPDSFeed {
  struct Link {
    var rel: String
    var href: URL
    var type: String
    var title: String?
    var length: Int64?
  }

  struct Entry {
    var id = ""
    var title = ""
    var authors: [String] = []
    var summary: String?
    var content: String?
    var updated: String?
    var published: String?
    var publisher: String?
    var categories: [String] = []
    var links: [Link] = []
    var seriesName: String?
    var seriesIndex: String?

    var acquisitionLinks: [Link] { links.filter { $0.rel.hasPrefix("http://opds-spec.org/acquisition") } }
    var imageLink: Link? {
      links.first { $0.rel == "http://opds-spec.org/image" || $0.rel == "x-stanza-cover-image" }
        ?? links.first { $0.rel == "http://opds-spec.org/image/thumbnail" || $0.rel == "x-stanza-cover-image-thumbnail" }
    }
    var navigationLink: Link? {
      links.first { $0.type.contains("atom+xml") && !$0.rel.hasPrefix("http://opds-spec.org/acquisition") }
    }
  }

  var title = ""
  var entries: [Entry] = []
  var links: [Link] = []

  var nextURL: URL? { links.first { $0.rel == "next" }?.href }
  var searchLink: Link? { links.first { $0.rel == "search" } }

  static func parse(_ data: Data, baseURL: URL) throws -> OPDSFeed {
    let delegate = Delegate(baseURL: baseURL)
    let parser = XMLParser(data: data)
    parser.shouldProcessNamespaces = true
    parser.delegate = delegate
    guard parser.parse() else {
      throw AppError(String(localized: "Der Katalog konnte nicht gelesen werden."))
    }
    return delegate.feed
  }

  /// Reads the search template out of an OpenSearch description document.
  static func openSearchTemplate(_ data: Data) -> String? {
    final class OSD: NSObject, XMLParserDelegate {
      var template: String?
      func parser(_ parser: XMLParser, didStartElement name: String, namespaceURI: String?, qualifiedName: String?, attributes: [String: String] = [:]) {
        guard name == "Url", template == nil || attributes["type"]?.contains("atom") == true else { return }
        template = attributes["template"]
      }
    }
    let osd = OSD()
    let parser = XMLParser(data: data)
    parser.shouldProcessNamespaces = true
    parser.delegate = osd
    parser.parse()
    return osd.template
  }

  private final class Delegate: NSObject, XMLParserDelegate {
    let baseURL: URL
    var feed = OPDSFeed()
    var entry: Entry?
    var text = ""
    var stack: [String] = []
    var inAuthor = false
    var inPublisher = false
    var contentDepth = 0

    init(baseURL: URL) { self.baseURL = baseURL }

    func parser(
      _ parser: XMLParser, didStartElement name: String, namespaceURI: String?, qualifiedName: String?,
      attributes: [String: String] = [:]
    ) {
      if contentDepth > 0 {
        contentDepth += 1
        if name == "br" || name == "p" { text += "\n" }
        return
      }
      stack.append(name)
      text = ""
      switch name {
      case "entry":
        entry = Entry()
      case "author":
        inAuthor = true
      case "publisher":
        inPublisher = true
      case "content", "summary":
        if entry != nil, attributes["type"] == "xhtml" { contentDepth = 1 }
      case "link":
        guard let href = attributes["href"], let url = URL(string: href, relativeTo: baseURL)?.absoluteURL else { return }
        let link = Link(
          rel: attributes["rel"] ?? "",
          href: url,
          type: attributes["type"] ?? "",
          title: attributes["title"],
          length: attributes["length"].flatMap { Int64($0) }
        )
        if entry != nil { entry?.links.append(link) } else { feed.links.append(link) }
      case "category":
        if let label = attributes["label"] ?? attributes["term"] { entry?.categories.append(label) }
      case "series", "Series":
        // calibre:series / schema extensions
        if let value = attributes["name"] { entry?.seriesName = value }
        if let index = attributes["position"] ?? attributes["index"] { entry?.seriesIndex = index }
      default:
        break
      }
    }

    func parser(_ parser: XMLParser, foundCharacters string: String) {
      text += string
    }

    func parser(_ parser: XMLParser, foundCDATA CDATABlock: Data) {
      text += String(data: CDATABlock, encoding: .utf8) ?? ""
    }

    func parser(_ parser: XMLParser, didEndElement name: String, namespaceURI: String?, qualifiedName: String?) {
      if contentDepth > 1 {
        contentDepth -= 1
        return
      }
      if contentDepth == 1 {
        contentDepth = 0
      }
      _ = stack.popLast()
      let value = text.trimmingCharacters(in: .whitespacesAndNewlines)
      if entry != nil {
        switch name {
        case "title": if !inAuthor { entry?.title = value }
        case "id": entry?.id = value
        case "name":
          if inAuthor, !value.isEmpty { entry?.authors.append(value) }
          if inPublisher, !value.isEmpty { entry?.publisher = value }
        case "author": inAuthor = false
        case "publisher": inPublisher = false
        // Read the old value first: "entry?.x = … ?? entry?.x" would access entry
        // twice at once, which Swift's exclusivity check stops with a crash.
        case "summary":
          if let summary = value.nilIfEmpty { entry?.summary = summary }
        case "content": entry?.content = text
        case "updated": entry?.updated = value
        case "published", "issued", "date":
          if let published = value.nilIfEmpty { entry?.published = published }
        case "entry":
          if let entry { feed.entries.append(entry) }
          self.entry = nil
        default: break
        }
      } else if name == "title", feed.title.isEmpty {
        feed.title = value
      }
      text = ""
    }
  }
}
