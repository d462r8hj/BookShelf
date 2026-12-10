import SwiftUI

struct ReaderView: View {
  @StateObject private var session: ReaderSession
  @ObservedObject private var settings = ReaderSettings.shared
  @Environment(\.dismiss) private var dismiss
  @State private var showsTOC = false
  @State private var showsAppearance = false
  @State private var scrubValue: Double?

  init(book: Book) {
    _session = StateObject(wrappedValue: ReaderSession(book: book))
  }

  private var isComic: Bool {
    if case .ready(.comic) = session.phase { return true }
    return false
  }

  private var isPDF: Bool {
    if case .ready(.pdf) = session.phase { return true }
    return false
  }

  private var background: Color {
    if isComic { return .black }
    if isPDF { return Color(.secondarySystemBackground) }
    return Color(settings.theme.background)
  }

  private var foreground: Color {
    if isComic { return .white }
    if isPDF { return .primary }
    return Color(settings.theme.text)
  }

  private var colorScheme: ColorScheme {
    if isComic { return .dark }
    if isPDF { return .light }
    return settings.theme.isDark ? .dark : .light
  }

  var body: some View {
    ZStack {
      background.ignoresSafeArea()
      content
      if case .ready = session.phase {
        chrome
      }
    }
    .preferredColorScheme(colorScheme)
    .statusBarHidden(!session.chromeVisible)
    .task { await session.load() }
    .sheet(isPresented: $showsTOC) { tocSheet }
    .sheet(isPresented: $showsAppearance) { AppearanceSheet() }
  }

  @ViewBuilder private var content: some View {
    switch session.phase {
    case .loading(let text, let value):
      VStack(spacing: 18) {
        ShelfCover(book: session.book, height: 220)
          .frame(width: 160)
        if let value {
          ProgressView(value: value).frame(width: 180)
        } else {
          ProgressView()
        }
        Text(text).font(.footnote).foregroundColor(.secondary)
        Button("Abbrechen") { close() }.secondaryButton()
      }
      .foregroundColor(foreground)
    case .failed(let message):
      VStack(spacing: 14) {
        Image(systemName: "exclamationmark.triangle").font(.system(size: 40)).foregroundColor(.orange)
        Text("Das Buch kann nicht geöffnet werden").font(.headline)
        Text(message).font(.subheadline).foregroundColor(.secondary).multilineTextAlignment(.center)
        Button("Schließen") { close() }.prominentButton()
      }
      .padding(32)
    case .ready(let content):
      switch content {
      case .epub(let publication, let position):
        EPUBReaderView(publication: publication, position: position, session: session)
          .ignoresSafeArea()
      case .pdf(let url, let position):
        PDFReaderView(url: url, position: position, session: session)
          .ignoresSafeArea()
      case .comic(let source, let position, let rtl):
        ComicReaderView(source: source, position: position, rightToLeft: rtl, session: session)
          .ignoresSafeArea()
      }
    }
  }

  // MARK: Chrome

  private var chrome: some View {
    VStack(spacing: 0) {
      if session.chromeVisible {
        HStack(spacing: 10) {
          GlassIconButton(systemName: "xmark", size: 40) { close() }
          Spacer(minLength: 8)
          VStack(spacing: 1) {
            Text(session.book.title).font(.footnote.weight(.semibold)).lineLimit(1)
            if let chapter = session.chapterTitle, !chapter.isEmpty {
              Text(chapter).font(.caption2).foregroundColor(.secondary).lineLimit(1)
            }
          }
          .padding(.horizontal, 14)
          .padding(.vertical, 7)
          .glassCapsule()
          Spacer(minLength: 8)
          HStack(spacing: 10) {
            if !session.toc.isEmpty {
              GlassIconButton(systemName: "list.bullet", size: 40) { showsTOC = true }
            }
            if session.isEPUB {
              GlassIconButton(systemName: "textformat.size", size: 40) { showsAppearance = true }
            }
          }
        }
        .glassGroup()
        .padding(.horizontal, 12)
        .padding(.top, 4)
        .transition(.move(edge: .top).combined(with: .opacity))
      }
      Spacer()
      if session.chromeVisible {
        VStack(spacing: 8) {
          Slider(
            value: Binding(get: { scrubValue ?? session.progress }, set: { scrubValue = $0 }),
            in: 0...1
          ) { editing in
            if !editing, let value = scrubValue {
              session.controller?.go(toProgress: min(value, 0.9999))
              scrubValue = nil
            }
          }
          HStack {
            Text(scrubValue.map(Formatting.percent) ?? session.pageLabel)
            Spacer()
            Text(Formatting.percent(scrubValue ?? session.progress))
          }
          .font(.caption.monospacedDigit())
          .foregroundColor(.secondary)
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 12)
        .glassPanel(cornerRadius: 24)
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .transition(.move(edge: .bottom).combined(with: .opacity))
      } else if !session.pageLabel.isEmpty, !isComic {
        Text(session.pageLabel)
          .font(.caption2.monospacedDigit())
          .foregroundColor(foreground.opacity(0.45))
          .padding(.bottom, 4)
      }
    }
    .foregroundColor(foreground)
  }

  private var tocSheet: some View {
    NavigationView {
      List(session.toc) { item in
        Button {
          session.controller?.go(to: item)
          showsTOC = false
        } label: {
          HStack {
            Text(item.title)
              .padding(.leading, CGFloat(item.level) * 14)
              .foregroundColor(.primary)
            Spacer()
            if let page = item.page {
              Text("\(page)").foregroundColor(.secondary).monospacedDigit()
            }
          }
        }
      }
      .listStyle(.plain)
      .navigationTitle("Inhalt")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .confirmationAction) {
          Button("Fertig") { showsTOC = false }
        }
      }
    }
    .navigationViewStyle(.stack)
  }

  private func close() {
    session.close()
    dismiss()
  }
}

/// "Aa" sheet: themes, text size, font and layout, like Apple Books.
struct AppearanceSheet: View {
  @ObservedObject private var settings = ReaderSettings.shared
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    NavigationView {
      Form {
        Section {
          HStack(spacing: 0) {
            Button {
              settings.fontSize = max(0.6, settings.fontSize - 0.1)
            } label: {
              Text("A").font(.system(size: 15)).frame(maxWidth: .infinity, minHeight: 36)
            }
            .buttonStyle(.borderless)
            Divider().frame(height: 24)
            Text(Formatting.percent(settings.fontSize))
              .font(.footnote.monospacedDigit())
              .foregroundColor(.secondary)
              .frame(width: 64)
            Divider().frame(height: 24)
            Button {
              settings.fontSize = min(2.5, settings.fontSize + 0.1)
            } label: {
              Text("A").font(.system(size: 24)).frame(maxWidth: .infinity, minHeight: 36)
            }
            .buttonStyle(.borderless)
          }
        }

        Section("Thema") {
          HStack(spacing: 12) {
            ForEach(ReaderTheme.allCases) { theme in
              Button {
                settings.theme = theme
              } label: {
                VStack(spacing: 6) {
                  Text("Aa")
                    .font(.system(size: 20, weight: .medium, design: .serif))
                    .foregroundColor(Color(theme.text))
                    .frame(maxWidth: .infinity, minHeight: 54)
                    .background(Color(theme.background), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .overlay(
                      RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(settings.theme == theme ? Color.accentColor : Color.secondary.opacity(0.3), lineWidth: settings.theme == theme ? 2.5 : 1)
                    )
                  Text(theme.title).font(.caption2).foregroundColor(.primary)
                }
              }
              .buttonStyle(.plain)
            }
          }
          .padding(.vertical, 4)
        }

        Section("Schrift") {
          Picker("Schrift", selection: $settings.fontRaw) {
            ForEach(ReaderFont.allCases) { font in
              Text(font.title)
                .font(font == .original ? .body : .custom(font.rawValue, size: 17))
                .tag(font.rawValue)
            }
          }
          Picker("Zeilenabstand", selection: $settings.lineHeight) {
            Text("Original").tag(0.0)
            Text("Eng").tag(1.2)
            Text("Normal").tag(1.5)
            Text("Weit").tag(1.8)
          }
          Toggle("Blocksatz", isOn: $settings.justify)
        }

        Section {
          Toggle("Scrollen statt Blättern", isOn: $settings.scroll)
        }
      }
      .navigationTitle("Darstellung")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .confirmationAction) {
          Button("Fertig") { dismiss() }
        }
      }
    }
    .navigationViewStyle(.stack)
  }
}
