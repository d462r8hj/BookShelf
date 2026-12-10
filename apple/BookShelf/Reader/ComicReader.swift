import ReadiumZIPFoundation
import SwiftUI
import UIKit

/// Page images of a comic, from the server or from a local archive.
@MainActor
protocol PageSource: AnyObject {
  var count: Int { get }
  func image(at index: Int) async -> UIImage?
  func prefetch(around index: Int)
}

private var maxPagePixel: CGFloat {
  let screen = UIScreen.main.bounds.size
  return max(screen.width, screen.height) * UIScreen.main.scale * 1.5
}

/// Streams pages from Komga.
@MainActor
final class RemotePageSource: PageSource {
  private let requests: [URLRequest]
  private let cache = NSCache<NSNumber, UIImage>()
  private var inflight: [Int: Task<UIImage?, Never>] = [:]

  init(requests: [URLRequest]) {
    self.requests = requests
    cache.countLimit = 8
  }

  var count: Int { requests.count }

  func image(at index: Int) async -> UIImage? {
    guard requests.indices.contains(index) else { return nil }
    if let image = cache.object(forKey: index as NSNumber) { return image }
    if let task = inflight[index] { return await task.value }
    let request = requests[index]
    let pixel = maxPagePixel
    let task = Task<UIImage?, Never> {
      guard let (data, _) = try? await HTTP.data(request) else { return nil }
      return await Task.detached { ImageLoader.downsample(data, maxPixel: pixel) }.value
    }
    inflight[index] = task
    let image = await task.value
    inflight[index] = nil
    if let image { cache.setObject(image, forKey: index as NSNumber) }
    return image
  }

  func prefetch(around index: Int) {
    for next in [index + 1, index + 2, index - 1] where requests.indices.contains(next) {
      if cache.object(forKey: next as NSNumber) == nil, inflight[next] == nil {
        Task { _ = await image(at: next) }
      }
    }
  }
}

/// Reads pages out of a CBZ file.
@MainActor
final class ArchivePageSource: PageSource {
  private let worker: Worker
  let count: Int
  private let cache = NSCache<NSNumber, UIImage>()

  private final class Worker: @unchecked Sendable {
    let archive: Archive
    let entries: [Entry]

    init(archive: Archive, entries: [Entry]) {
      self.archive = archive
      self.entries = entries
    }

    static func open(_ url: URL) async throws -> Worker {
      let archive = try await Archive(url: url, accessMode: .read)
      let images = ["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "avif"]
      let entries = try await archive.entries()
        .filter { $0.type == .file && images.contains(($0.path as NSString).pathExtension.lowercased()) && !$0.path.contains("__MACOSX") }
        .sorted { $0.path.localizedStandardCompare($1.path) == .orderedAscending }
      return Worker(archive: archive, entries: entries)
    }

    func data(at index: Int) async -> Data? {
      let buffer = Buffer()
      _ = try? await archive.extract(entries[index], skipCRC32: true) { chunk in buffer.append(chunk) }
      let data = buffer.data
      return data.isEmpty ? nil : data
    }
  }

  private final class Buffer: @unchecked Sendable {
    private let lock = NSLock()
    private var storage = Data()
    func append(_ chunk: Data) {
      lock.lock()
      storage.append(chunk)
      lock.unlock()
    }
    var data: Data {
      lock.lock()
      defer { lock.unlock() }
      return storage
    }
  }

  private init(worker: Worker) {
    self.worker = worker
    self.count = worker.entries.count
    cache.countLimit = 8
  }

  static func open(_ url: URL) async throws -> ArchivePageSource {
    let worker = try await Worker.open(url)
    guard !worker.entries.isEmpty else { throw AppError(String(localized: "Im Comic wurden keine Bilder gefunden.")) }
    return ArchivePageSource(worker: worker)
  }

  func image(at index: Int) async -> UIImage? {
    guard index >= 0, index < count else { return nil }
    if let image = cache.object(forKey: index as NSNumber) { return image }
    guard let data = await worker.data(at: index) else { return nil }
    let pixel = maxPagePixel
    let image = await Task.detached { ImageLoader.downsample(data, maxPixel: pixel) }.value
    if let image { cache.setObject(image, forKey: index as NSNumber) }
    return image
  }

  func prefetch(around index: Int) {
    for next in [index + 1, index - 1] where next >= 0 && next < count && cache.object(forKey: next as NSNumber) == nil {
      Task { _ = await image(at: next) }
    }
  }
}

// MARK: - Viewer

final class ComicReaderController: UIViewController, ReaderControlling, UIPageViewControllerDataSource, UIPageViewControllerDelegate {
  private let source: PageSource
  private let rightToLeft: Bool
  private let startIndex: Int
  private weak var session: ReaderSession?
  private let pager = UIPageViewController(transitionStyle: .scroll, navigationOrientation: .horizontal, options: [.interPageSpacing: 12])
  private var currentIndex = 0

  init(source: PageSource, position: ReadingPosition?, rightToLeft: Bool, session: ReaderSession) {
    self.source = source
    self.rightToLeft = rightToLeft
    self.session = session
    let page = position?.page ?? position.map { Int($0.progress * Double(source.count)) + 1 } ?? 1
    startIndex = min(max(page - 1, 0), max(source.count - 1, 0))
    super.init(nibName: nil, bundle: nil)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { fatalError() }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .black
    pager.dataSource = self
    pager.delegate = self
    addChild(pager)
    pager.view.frame = view.bounds
    pager.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(pager.view)
    pager.didMove(toParent: self)
    show(startIndex, animated: false)
  }

  private func page(_ index: Int) -> ComicPageController {
    let page = ComicPageController(index: index, source: source)
    page.onTap = { [weak self] x in self?.tapped(x) }
    return page
  }

  private func show(_ index: Int, animated: Bool) {
    guard index >= 0, index < source.count else { return }
    let forward = index >= currentIndex
    let direction: UIPageViewController.NavigationDirection = (forward != rightToLeft) ? .forward : .reverse
    pager.setViewControllers([page(index)], direction: direction, animated: animated)
    pageShown(index)
  }

  private func pageShown(_ index: Int) {
    currentIndex = index
    source.prefetch(around: index)
    let count = max(source.count, 1)
    var position = ReadingPosition(progress: Double(index + 1) / Double(count), page: index + 1, pageCount: count)
    position.finished = index + 1 == count
    session?.positionChanged(position, label: String(localized: "Seite \(index + 1) von \(count)"), chapter: nil)
  }

  private func tapped(_ x: CGFloat) {
    if x < 0.25 {
      rightToLeft ? goForward() : goBackward()
    } else if x > 0.75 {
      rightToLeft ? goBackward() : goForward()
    } else {
      session?.toggleChrome()
    }
  }

  // Right-to-left comics swap the meaning of "before" and "after".
  func pageViewController(_ pageViewController: UIPageViewController, viewControllerBefore viewController: UIViewController) -> UIViewController? {
    guard let index = (viewController as? ComicPageController)?.index else { return nil }
    let target = rightToLeft ? index + 1 : index - 1
    return target >= 0 && target < source.count ? page(target) : nil
  }

  func pageViewController(_ pageViewController: UIPageViewController, viewControllerAfter viewController: UIViewController) -> UIViewController? {
    guard let index = (viewController as? ComicPageController)?.index else { return nil }
    let target = rightToLeft ? index - 1 : index + 1
    return target >= 0 && target < source.count ? page(target) : nil
  }

  func pageViewController(
    _ pageViewController: UIPageViewController, didFinishAnimating finished: Bool, previousViewControllers: [UIViewController],
    transitionCompleted completed: Bool
  ) {
    guard completed, let index = (pageViewController.viewControllers?.first as? ComicPageController)?.index else { return }
    pageShown(index)
  }

  func go(to item: TOCItem) {
    if let page = item.page { show(page - 1, animated: false) }
  }

  func go(toProgress progress: Double) {
    show(min(Int(progress * Double(source.count)), source.count - 1), animated: false)
  }

  func goForward() { show(currentIndex + 1, animated: true) }
  func goBackward() { show(currentIndex - 1, animated: true) }
}

/// One zoomable page.
final class ComicPageController: UIViewController, UIScrollViewDelegate {
  let index: Int
  private let source: PageSource
  private let scrollView = UIScrollView()
  private let imageView = UIImageView()
  private let spinner = UIActivityIndicatorView(style: .medium)
  var onTap: ((CGFloat) -> Void)?

  init(index: Int, source: PageSource) {
    self.index = index
    self.source = source
    super.init(nibName: nil, bundle: nil)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { fatalError() }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .black
    scrollView.frame = view.bounds
    scrollView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    scrollView.delegate = self
    scrollView.minimumZoomScale = 1
    scrollView.maximumZoomScale = 4
    scrollView.showsVerticalScrollIndicator = false
    scrollView.showsHorizontalScrollIndicator = false
    scrollView.contentInsetAdjustmentBehavior = .never
    view.addSubview(scrollView)
    imageView.frame = scrollView.bounds
    imageView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    imageView.contentMode = .scaleAspectFit
    scrollView.addSubview(imageView)
    spinner.color = .white
    spinner.center = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
    spinner.autoresizingMask = [.flexibleLeftMargin, .flexibleRightMargin, .flexibleTopMargin, .flexibleBottomMargin]
    spinner.startAnimating()
    view.addSubview(spinner)

    let doubleTap = UITapGestureRecognizer(target: self, action: #selector(doubleTapped(_:)))
    doubleTap.numberOfTapsRequired = 2
    scrollView.addGestureRecognizer(doubleTap)
    let tap = UITapGestureRecognizer(target: self, action: #selector(tapped(_:)))
    tap.require(toFail: doubleTap)
    scrollView.addGestureRecognizer(tap)

    Task { @MainActor in
      let image = await source.image(at: index)
      spinner.stopAnimating()
      imageView.image = image
      if image == nil {
        let label = UILabel()
        label.text = String(localized: "Seite konnte nicht geladen werden")
        label.textColor = .lightGray
        label.font = .preferredFont(forTextStyle: .footnote)
        label.sizeToFit()
        label.center = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
        view.addSubview(label)
      }
    }
  }

  func viewForZooming(in scrollView: UIScrollView) -> UIView? { imageView }

  @objc private func tapped(_ recognizer: UITapGestureRecognizer) {
    guard scrollView.zoomScale <= 1.01 else {
      onTap?(0.5)
      return
    }
    onTap?(recognizer.location(in: view).x / max(view.bounds.width, 1))
  }

  @objc private func doubleTapped(_ recognizer: UITapGestureRecognizer) {
    if scrollView.zoomScale > 1.01 {
      scrollView.setZoomScale(1, animated: true)
    } else {
      let point = recognizer.location(in: imageView)
      let size = CGSize(width: scrollView.bounds.width / 2.5, height: scrollView.bounds.height / 2.5)
      scrollView.zoom(to: CGRect(x: point.x - size.width / 2, y: point.y - size.height / 2, width: size.width, height: size.height), animated: true)
    }
  }
}

struct ComicReaderView: UIViewControllerRepresentable {
  let source: PageSource
  let position: ReadingPosition?
  let rightToLeft: Bool
  let session: ReaderSession

  func makeUIViewController(context: Context) -> ComicReaderController {
    let controller = ComicReaderController(source: source, position: position, rightToLeft: rightToLeft, session: session)
    session.controller = controller
    return controller
  }

  func updateUIViewController(_ controller: ComicReaderController, context: Context) {}
}
