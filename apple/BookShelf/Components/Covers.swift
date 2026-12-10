import SwiftUI
import UIKit

/// Loads and caches images, sending the matching server's auth headers.
@MainActor
final class ImageLoader {
  static let shared = ImageLoader()

  private let cache = NSCache<NSString, UIImage>()
  private var inflight: [String: Task<UIImage?, Never>] = [:]
  private let urlCache: URLCache
  private let session: URLSession
  let diskCacheURL: URL?

  private init() {
    let folder = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("Covers", isDirectory: true)
    diskCacheURL = folder
    urlCache = URLCache(memoryCapacity: 8 * 1024 * 1024, diskCapacity: 200 * 1024 * 1024, directory: folder)
    let config = URLSessionConfiguration.default
    config.urlCache = urlCache
    config.requestCachePolicy = .returnCacheDataElseLoad
    config.timeoutIntervalForRequest = 30
    session = URLSession(configuration: config)
    cache.countLimit = 120
  }

  func cached(_ url: URL, maxPixel: CGFloat) -> UIImage? {
    cache.object(forKey: "\(Int(maxPixel))|\(url.absoluteString)" as NSString)
  }

  func clear() {
    cache.removeAllObjects()
    urlCache.removeAllCachedResponses()
  }

  func image(for url: URL, maxPixel: CGFloat = 600) async -> UIImage? {
    // Cached per size: a small thumbnail must not stand in for a large cover.
    let key = "\(Int(maxPixel))|\(url.absoluteString)"
    if let image = cache.object(forKey: key as NSString) { return image }
    if let task = inflight[key] { return await task.value }
    let headers = ServerStore.shared.headers(for: url)
    let session = session
    let task = Task<UIImage?, Never> {
      let data: Data?
      if url.isFileURL {
        data = try? Data(contentsOf: url)
      } else {
        var request = URLRequest(url: url)
        headers.forEach { request.setValue($1, forHTTPHeaderField: $0) }
        if let (body, response) = try? await session.data(for: request),
          let status = (response as? HTTPURLResponse)?.statusCode, (200..<300).contains(status)
        {
          data = body
        } else {
          data = nil
        }
      }
      guard let data else { return nil }
      return await Task.detached { ImageLoader.downsample(data, maxPixel: maxPixel) }.value
    }
    inflight[key] = task
    let image = await task.value
    inflight[key] = nil
    if let image { cache.setObject(image, forKey: key as NSString) }
    return image
  }

  nonisolated static func downsample(_ data: Data, maxPixel: CGFloat) -> UIImage? {
    let options = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source = CGImageSourceCreateWithData(data as CFData, options) else { return nil }
    let thumbOptions =
      [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceShouldCacheImmediately: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: maxPixel,
      ] as CFDictionary
    guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOptions) else { return nil }
    return UIImage(cgImage: image)
  }
}

struct RemoteImage<Placeholder: View>: View {
  let url: URL?
  var contentMode: ContentMode = .fit
  var maxPixel: CGFloat = 600
  @ViewBuilder var placeholder: () -> Placeholder

  @State private var image: UIImage?

  var body: some View {
    Group {
      if let image {
        Image(uiImage: image).resizable().aspectRatio(contentMode: contentMode)
      } else {
        placeholder()
      }
    }
    .task(id: url) {
      guard let url else {
        image = nil
        return
      }
      if let cached = ImageLoader.shared.cached(url, maxPixel: maxPixel) {
        image = cached
        return
      }
      image = await ImageLoader.shared.image(for: url, maxPixel: maxPixel)
    }
  }
}

/// A book cover in the Apple Books style: natural aspect ratio, soft shadow, thin border.
struct BookCover: View {
  let book: Book
  var maxPixel: CGFloat = 500
  var cornerRadius: CGFloat = 4

  private var url: URL? { DownloadManager.shared.localCover(for: book) ?? book.coverURL }

  var body: some View {
    RemoteImage(url: url, maxPixel: maxPixel) { GeneratedCover(title: book.title, author: book.authorLine) }
      .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
          .strokeBorder(Color.primary.opacity(0.08), lineWidth: 0.5)
      )
      .shadow(color: .black.opacity(0.22), radius: 4, x: 0, y: 3)
  }
}

/// Placeholder cover with title and author, tinted from the title.
struct GeneratedCover: View {
  let title: String
  var author: String = ""

  private var tint: Color {
    let palette: [Color] = [.indigo, .teal, .brown, .purple, .orange, .blue, .green, .pink]
    let hash = title.unicodeScalars.reduce(0) { ($0 &* 31 &+ Int($1.value)) & 0xFFFF }
    return palette[hash % palette.count]
  }

  var body: some View {
    ZStack {
      LinearGradient(colors: [tint.opacity(0.85), tint], startPoint: .top, endPoint: .bottom)
      VStack(spacing: 6) {
        Text(title)
          .font(.system(size: 15, weight: .semibold, design: .serif))
          .multilineTextAlignment(.center)
          .lineLimit(4)
        if !author.isEmpty {
          Text(author)
            .font(.system(size: 11))
            .lineLimit(2)
            .opacity(0.85)
        }
      }
      .foregroundColor(.white)
      .padding(10)
      .minimumScaleFactor(0.6)
    }
    .aspectRatio(2 / 3, contentMode: .fit)
  }
}

/// A cover with a fixed box: the image sits at the bottom, like books on a shelf.
struct ShelfCover: View {
  let book: Book
  var height: CGFloat

  var body: some View {
    BookCover(book: book)
      .frame(maxHeight: height, alignment: .bottom)
      .frame(height: height, alignment: .bottom)
  }
}
