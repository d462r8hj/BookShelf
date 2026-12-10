import SwiftUI

/// Liquid Glass on iOS/macOS 26 and later, material blur before that.
extension View {
  @ViewBuilder
  func glassCircle(interactive: Bool = true) -> some View {
    if #available(iOS 26.0, *) {
      self.glassEffect(interactive ? .regular.interactive() : .regular, in: Circle())
    } else {
      self.background(.ultraThinMaterial, in: Circle())
    }
  }

  @ViewBuilder
  func glassCapsule(interactive: Bool = false) -> some View {
    if #available(iOS 26.0, *) {
      self.glassEffect(interactive ? .regular.interactive() : .regular, in: Capsule())
    } else {
      self.background(.ultraThinMaterial, in: Capsule())
    }
  }

  @ViewBuilder
  func glassPanel(cornerRadius: CGFloat = 22) -> some View {
    if #available(iOS 26.0, *) {
      self.glassEffect(.regular, in: RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
    } else {
      self.background(.regularMaterial, in: RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
    }
  }

  /// Groups neighbouring glass shapes so they blend on iOS 26.
  @ViewBuilder
  func glassGroup(spacing: CGFloat = 12) -> some View {
    if #available(iOS 26.0, *) {
      GlassEffectContainer(spacing: spacing) { self }
    } else {
      self
    }
  }

  /// Prominent action button: glass tinted on iOS 26, bordered prominent before.
  @ViewBuilder
  func prominentButton() -> some View {
    if #available(iOS 26.0, *) {
      self.buttonStyle(.glassProminent)
    } else {
      self.buttonStyle(.borderedProminent).buttonBorderShape(.capsule)
    }
  }

  @ViewBuilder
  func secondaryButton() -> some View {
    if #available(iOS 26.0, *) {
      self.buttonStyle(.glass)
    } else {
      self.buttonStyle(.bordered).buttonBorderShape(.capsule)
    }
  }
}

/// Round icon button floating over content, as in the Books reader.
struct GlassIconButton: View {
  let systemName: String
  var size: CGFloat = 44
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      Image(systemName: systemName)
        .font(.system(size: size * 0.4, weight: .semibold))
        .frame(width: size, height: size)
        .contentShape(Circle())
    }
    .buttonStyle(.plain)
    .glassCircle()
  }
}
