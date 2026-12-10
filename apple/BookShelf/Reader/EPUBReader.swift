import ReadiumNavigator
import ReadiumShared
import Combine
import SwiftUI
import UIKit

/// Hosts Readium's EPUB navigator.
final class EPUBReaderController: UIViewController, ReaderControlling, EPUBNavigatorDelegate {
  private let publication: Publication
  private let startPosition: ReadingPosition?
  private weak var session: ReaderSession?
  private var navigator: EPUBNavigatorViewController?
  private var adapter: DirectionalNavigationAdapter?
  private var positionCount = 0
  private var settingsObserver: AnyCancellable?

  init(publication: Publication, position: ReadingPosition?, session: ReaderSession) {
    self.publication = publication
    self.startPosition = position
    self.session = session
    super.init(nibName: nil, bundle: nil)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { fatalError() }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = ReaderSettings.shared.theme.background
    Task { await setUp() }
  }

  private func setUp() async {
    let initial = await initialLocator()
    do {
      let navigator = try EPUBNavigatorViewController(
        publication: publication,
        initialLocation: initial,
        config: EPUBNavigatorViewController.Configuration(
          preferences: Self.preferences(),
          contentInset: [.compact: (top: 44, bottom: 40), .regular: (top: 64, bottom: 56)]
        )
      )
      navigator.delegate = self
      addChild(navigator)
      navigator.view.frame = view.bounds
      navigator.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
      view.addSubview(navigator.view)
      navigator.didMove(toParent: self)
      self.navigator = navigator

      let adapter = DirectionalNavigationAdapter(
        pointerPolicy: .init(types: [.mouse, .touch]),
        animatedTransition: true
      )
      adapter.bind(to: navigator)
      self.adapter = adapter
      navigator.addObserver(.activate { [weak self] _ in
        self?.session?.toggleChrome()
        return true
      })
      settingsObserver = ReaderSettings.shared.objectWillChange.sink { [weak self] in
        DispatchQueue.main.async { self?.applySettings() }
      }
    } catch {
      session?.phase = .failed(String(localized: "Das Buch konnte nicht angezeigt werden."))
      return
    }

    positionCount = (try? await publication.positions().get().count) ?? 0
    if case .success(let links) = await publication.tableOfContents() {
      session?.toc = flatten(links, level: 0)
    }
    if let location = navigator?.currentLocation {
      report(location)
    }
  }

  private func initialLocator() async -> Locator? {
    guard let position = startPosition else { return nil }
    if let json = position.locatorJSON, let locator = try? Locator(jsonString: json) {
      // Hrefs from other readers may carry a leading slash or a server prefix.
      if publication.readingOrder.contains(where: { $0.href == locator.href.string }) {
        return locator
      }
      if let link = publication.readingOrder.first(where: { locator.href.string.hasSuffix($0.href) }),
        let base = await publication.locate(link)
      {
        return base.copy(locations: { $0.progression = locator.locations.progression })
      }
    }
    if let href = position.href, let link = publication.readingOrder.first(where: { href.hasSuffix($0.href) }),
      let base = await publication.locate(link)
    {
      return base.copy(locations: { $0.progression = position.progression ?? 0 })
    }
    if let index = position.resourceIndex, publication.readingOrder.indices.contains(index) {
      return await publication.locate(publication.readingOrder[index])
    }
    if position.progress > 0 {
      return await publication.locate(progression: position.progress)
    }
    return nil
  }

  private func flatten(_ links: [ReadiumShared.Link], level: Int) -> [TOCItem] {
    links.flatMap { link in
      [TOCItem(title: link.title ?? link.href, level: level, link: link)] + flatten(link.children, level: level + 1)
    }
  }

  static func preferences() -> EPUBPreferences {
    let settings = ReaderSettings.shared
    let theme = settings.theme
    let readiumTheme: Theme = theme == .original ? .light : (theme == .paper ? .sepia : .dark)
    return EPUBPreferences(
      backgroundColor: ReadiumNavigator.Color(hex: theme.hexBackground),
      fontFamily: settings.font == .original ? nil : FontFamily(rawValue: settings.font.rawValue),
      fontSize: settings.fontSize,
      lineHeight: settings.lineHeight > 0 ? settings.lineHeight : nil,
      publisherStyles: settings.font == .original && settings.lineHeight == 0 && !settings.justify,
      scroll: settings.scroll,
      textAlign: settings.justify ? .justify : nil,
      textColor: ReadiumNavigator.Color(hex: theme.hexText),
      theme: readiumTheme
    )
  }

  private func applySettings() {
    view.backgroundColor = ReaderSettings.shared.theme.background
    navigator?.submitPreferences(Self.preferences())
  }

  // MARK: Position

  private func report(_ locator: Locator) {
    let total = locator.locations.totalProgression ?? 0
    var position = ReadingPosition(progress: total)
    position.locatorJSON = try? locator.jsonString()
    position.href = locator.href.string
    position.progression = locator.locations.progression
    position.resourceIndex = publication.readingOrder.firstIndex { $0.href == locator.href.string }
    // Locators from a jump by progression may lack a position; estimate it then.
    let current = locator.locations.position
      ?? (positionCount > 0 ? min(positionCount, max(1, Int((total * Double(positionCount)).rounded(.up)))) : nil)
    position.finished = total >= 0.995 || (positionCount > 0 && current == positionCount)
    if position.finished { position.progress = 1 }
    let label: String
    if let current, positionCount > 0 {
      let left = positionCount - current
      label = left > 0 ? String(localized: "Seite \(current) von \(positionCount)") : String(localized: "Letzte Seite")
    } else {
      label = Formatting.percent(total)
    }
    session?.positionChanged(position, label: label, chapter: locator.title)
  }

  func navigator(_ navigator: Navigator, locationDidChange locator: Locator) {
    report(locator)
  }

  func navigator(_ navigator: Navigator, presentError error: NavigatorError) {}

  // MARK: ReaderControlling

  func go(to item: TOCItem) {
    guard let link = item.link else { return }
    Task { _ = await navigator?.go(to: link) }
  }

  func go(toProgress progress: Double) {
    Task {
      if let locator = await publication.locate(progression: progress) {
        _ = await navigator?.go(to: locator)
      }
    }
  }

  func goForward() { Task { _ = await navigator?.goForward(options: .animated) } }
  func goBackward() { Task { _ = await navigator?.goBackward(options: .animated) } }
}

struct EPUBReaderView: UIViewControllerRepresentable {
  let publication: Publication
  let position: ReadingPosition?
  let session: ReaderSession

  func makeUIViewController(context: Context) -> EPUBReaderController {
    let controller = EPUBReaderController(publication: publication, position: position, session: session)
    session.controller = controller
    return controller
  }

  func updateUIViewController(_ controller: EPUBReaderController, context: Context) {}
}
