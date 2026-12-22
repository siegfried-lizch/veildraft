import SwiftUI
import UniformTypeIdentifiers

@MainActor final class Shield {
  static let shared = Shield()
  private var covers = [UIWindow]()
  func show() {
    guard covers.isEmpty else { return }
    for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
      let window = UIWindow(windowScene: scene)
      window.windowLevel = .alert + 2
      window.rootViewController = UIHostingController(
        rootView: ZStack {
          Color.paper.ignoresSafeArea()
          VStack(spacing: 16) {
            Seal()
            Text("已保护当前底稿").foregroundStyle(Color.ink)
          }
        }.preferredColorScheme(.light))
      window.isUserInteractionEnabled = false
      window.isHidden = false
      covers.append(window)
    }
  }
  func hide() {
    covers.forEach { $0.isHidden = true }
    covers = []
  }
}
struct Paste: UIViewRepresentable {
  let accept: (String) -> Void
  final class Target: UIView {
    var accept: ((String) -> Void)?
    override func paste(itemProviders: [NSItemProvider]) {
      itemProviders.first?.loadObject(ofClass: NSString.self) { [weak self] value, _ in
        guard let string = value as? String else { return }
        DispatchQueue.main.async { self?.accept?(string) }
      }
    }
  }
  func makeCoordinator() -> Target {
    let t = Target()
    t.pasteConfiguration = UIPasteConfiguration(forAccepting: NSString.self)
    t.accept = accept
    return t
  }
  func makeUIView(context: Context) -> UIPasteControl {
    let c = UIPasteControl.Configuration()
    c.baseForegroundColor = UIColor(Color.ink)
    c.baseBackgroundColor = UIColor(Color.sheet)
    c.cornerStyle = .fixed
    let paste = UIPasteControl(configuration: c)
    paste.target = context.coordinator
    paste.accessibilityLabel = "粘贴文字"
    return paste
  }
  func updateUIView(_ uiView: UIPasteControl, context: Context) {}
}
@MainActor struct Clipboard {
  static func options(_ now: Date) -> [UIPasteboard.OptionsKey: Any] {
    [.localOnly: true, .expirationDate: now.addingTimeInterval(120)]
  }
  let count: Int
  let until: Date
  init(_ text: String) {
    let now = Date()
    let board = UIPasteboard.general
    board.setItems([[UTType.utf8PlainText.identifier: text]], options: Self.options(now))
    count = board.changeCount
    until = now.addingTimeInterval(120)
  }
  func clear() {
    let board = UIPasteboard.general
    if board.changeCount == count { board.items = [] }
  }
}
struct Activity: UIViewControllerRepresentable {
  let item: Any
  func makeUIViewController(context: Context) -> UIActivityViewController {
    UIActivityViewController(activityItems: [item], applicationActivities: nil)
  }
  func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}
