import PDFKit
import SwiftUI
import UIKit

final class PDFReaderController: UIViewController, ReaderControlling, UIGestureRecognizerDelegate {
  private let url: URL
  private let startPosition: ReadingPosition?
  private weak var session: ReaderSession?
  private let pdfView = PDFView()

  init(url: URL, position: ReadingPosition?, session: ReaderSession) {
    self.url = url
    self.startPosition = position
    self.session = session
    super.init(nibName: nil, bundle: nil)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { fatalError() }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .secondarySystemBackground
    pdfView.frame = view.bounds
    pdfView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    pdfView.backgroundColor = .secondarySystemBackground
    pdfView.displayMode = .singlePage
    pdfView.displayDirection = .horizontal
    pdfView.usePageViewController(true)
    pdfView.autoScales = true
    pdfView.pageShadowsEnabled = true
    view.addSubview(pdfView)

    let tap = UITapGestureRecognizer(target: self, action: #selector(tapped(_:)))
    tap.delegate = self
    pdfView.addGestureRecognizer(tap)

    guard let document = PDFDocument(url: url) else {
      session?.phase = .failed(String(localized: "Die PDF-Datei ist beschädigt."))
      return
    }
    pdfView.document = document
    if let page = startPosition?.page ?? startPosition.map({ Int(($0.progress * Double(document.pageCount)).rounded(.down)) + 1 }),
      page > 1, let target = document.page(at: min(page, document.pageCount) - 1)
    {
      pdfView.go(to: target)
    }
    session?.toc = outline(document.outlineRoot, level: -1, document: document)
    NotificationCenter.default.addObserver(self, selector: #selector(pageChanged), name: .PDFViewPageChanged, object: pdfView)
    DispatchQueue.main.async { self.pageChanged() }
  }

  private func outline(_ node: PDFOutline?, level: Int, document: PDFDocument) -> [TOCItem] {
    guard let node else { return [] }
    var items: [TOCItem] = []
    if level >= 0, let label = node.label, let page = node.destination?.page {
      items.append(TOCItem(title: label, level: level, page: document.index(for: page) + 1))
    }
    for index in 0..<node.numberOfChildren {
      items += outline(node.child(at: index), level: level + 1, document: document)
    }
    return items
  }

  @objc private func pageChanged() {
    guard let document = pdfView.document, let page = pdfView.currentPage else { return }
    let number = document.index(for: page) + 1
    let count = max(document.pageCount, 1)
    var position = ReadingPosition(progress: Double(number) / Double(count), page: number, pageCount: count)
    position.finished = number == count
    session?.positionChanged(position, label: String(localized: "Seite \(number) von \(count)"), chapter: nil)
  }

  @objc private func tapped(_ recognizer: UITapGestureRecognizer) {
    let x = recognizer.location(in: view).x / max(view.bounds.width, 1)
    if x < 0.25 {
      goBackward()
    } else if x > 0.75 {
      goForward()
    } else {
      session?.toggleChrome()
    }
  }

  func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
    true
  }

  func go(to item: TOCItem) {
    guard let page = item.page, let target = pdfView.document?.page(at: page - 1) else { return }
    pdfView.go(to: target)
  }

  func go(toProgress progress: Double) {
    guard let document = pdfView.document, document.pageCount > 0 else { return }
    let index = min(Int(progress * Double(document.pageCount)), document.pageCount - 1)
    if let page = document.page(at: index) { pdfView.go(to: page) }
  }

  func goForward() { pdfView.goToNextPage(nil) }
  func goBackward() { pdfView.goToPreviousPage(nil) }
}

struct PDFReaderView: UIViewControllerRepresentable {
  let url: URL
  let position: ReadingPosition?
  let session: ReaderSession

  func makeUIViewController(context: Context) -> PDFReaderController {
    let controller = PDFReaderController(url: url, position: position, session: session)
    session.controller = controller
    return controller
  }

  func updateUIViewController(_ controller: PDFReaderController, context: Context) {}
}
