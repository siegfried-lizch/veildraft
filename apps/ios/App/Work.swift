import SwiftUI
import UniformTypeIdentifiers

extension Color {
  init(_ value: Int) {
    self.init(
      red: Double(value >> 16) / 255, green: Double(value >> 8 & 255) / 255,
      blue: Double(value & 255) / 255)
  }
  static let paper = Color(0xf6f2ea), sheet = Color(0xfffdf8), ink = Color(0x1d1b18),
    soft = Color(0x433e37), mute = Color(0x736b60), rule = Color(0xddd3c3), line = Color(0xc8bdab),
    seal = Color(0xb3261e), deep = Color(0x921f19), sealLine = Color(0xe8c4b3),
    wash = Color(0xf8efe4), ochre = Color(0x8a6414), sand = Color(0xfbf3dd), pine = Color(0x3f5a28),
    blood = Color(0x721f30), blueBlack = Color(0x2f4a6d)
}
extension Font {
  static var heading: Font {
    .custom(headingName, size: 20, relativeTo: .headline)
  }
  static let headingName =
    [
      "STSongti-SC-Bold", "SongtiSC-Bold", "STSongti-SC-Regular",
      "SongtiSC-Regular", "VeilDraftSerif-Regular", "HiraMinProN-W6",
    ].first {
      UIFont(name: $0, size: 20) != nil
    } ?? "HiraMinProN-W3"
  static var sectionTitle: Font {
    .custom(headingName, size: 17, relativeTo: .headline)
  }
}
struct Seal: View {
  var body: some View {
    Text("素").font(.heading).foregroundStyle(Color.sheet).frame(width: 32, height: 32).background(
      Color.seal)
  }
}
struct Line: View { var body: some View { Color.ink.frame(height: 1.5) } }
struct Dot: View {
  var body: some View {
    Path { p in
      p.move(to: .zero)
      p.addLine(to: CGPoint(x: 2000, y: 0))
    }.stroke(Color.line, style: StrokeStyle(lineWidth: 1, dash: [2, 3])).frame(height: 1).clipped()
  }
}
struct PaperButton: ButtonStyle {
  var primary = false
  @Environment(\.isEnabled) var enabled
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.font(.headline).frame(maxWidth: .infinity, minHeight: primary ? 46 : 44)
      .foregroundStyle(!enabled ? Color.mute : primary ? .sheet : .ink)
      .background(
        !enabled
          ? Color.rule
          : primary
            ? (configuration.isPressed ? .deep : .seal) : configuration.isPressed ? .wash : .sheet
      )
      .overlay(RoundedRectangle(cornerRadius: 3).stroke(primary ? Color.clear : .line))
      .clipShape(RoundedRectangle(cornerRadius: 3))
  }
}
struct Small: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.frame(minWidth: 44, minHeight: 44).contentShape(Rectangle()).opacity(
      configuration.isPressed ? 0.6 : 1)
  }
}
extension View {
  func mainAction() -> some View { buttonStyle(PaperButton(primary: true)) }
  func note() -> some View { font(.footnote).foregroundStyle(Color.mute) }
  func warning() -> some View {
    font(.footnote).padding(6).foregroundStyle(Color.ochre).background(Color.sand)
  }
}
@main struct VeilDraftApp: App {
  @StateObject var s = Store()
  var body: some Scene { WindowGroup { Work().environmentObject(s) } }
}
struct Work: View {
  @EnvironmentObject var s: Store
  @Environment(\.scenePhase) var phase
  @FocusState var typing: Bool
  @State var abandon = false
  @State var force = false
  var top: Bool { [.home, .records, .settings].contains(s.page) }
  var body: some View {
    content
      .background(Color.paper.ignoresSafeArea()).foregroundStyle(Color.ink).tint(.ink)
      .buttonStyle(Small()).preferredColorScheme(.light)
      .sheet(
        item: $s.panel,
        onDismiss: {
          if s.panel != .residue { s.hits = [] }
          if s.page == .records && s.shareItem is URL { s.clean("Outbox") }
          if s.shareItem is URL || !(s.shareItem as? String ?? "").isEmpty { s.checkGroup = true }
          s.keyID = ""
          s.shareItem = ""
          s.drain()
        }
      ) { p in
        Group {
          if p == .share {
            Activity(item: s.shareItem)
          } else {
            VStack(spacing: 0) {
              Line().padding(.horizontal, 16)
              HStack {
                Spacer()
                Button("完成") { s.panel = nil }
              }.padding(.horizontal, 16)
              if p == .residue {
                ResiduePanel().padding(.horizontal, 16)
              } else {
                ScrollView { PanelView(panel: p).padding(.horizontal, 16) }
              }
            }.background(Color.paper)
              .presentationDetents(p == .residue ? [.large] : [.fraction(0.60), .fraction(0.85)])
              .presentationCornerRadius(3)
          }
        }.preferredColorScheme(.light).foregroundStyle(Color.ink).tint(.ink).buttonStyle(Small())
      }
      .fileImporter(
        isPresented: $s.picking,
        allowedContentTypes: (s.documents ? Transfer.documents : Transfer.keys).compactMap {
          UTType(filenameExtension: $0)
        }
      ) { result in
        if case .success(let u) = result { s.receive(u) }
      }
      .alert("放弃本次核对？", isPresented: $abandon) {
        Button("放弃", role: .destructive) { s.reset() }
        Button("继续核对", role: .cancel) {}
      }
      .onOpenURL { url in
        s.incoming.append(url)
        s.drain()
      }
      .onAppear { s.start() }
      .onChange(of: s.page) { _ in
        force = false
        typing = false
      }
      .onChange(of: s.text) { v in if v.isEmpty { s.drain() } }
      .onChange(of: phase) { p in
        if p == .active {
          Shield.shared.hide()
          s.checkGroup = true
          s.drain()
        } else {
          Shield.shared.show()
          if p == .background { s.release("Background") }
        }
      }
      .onReceive(
        NotificationCenter.default.publisher(for: UIApplication.willResignActiveNotification)
      ) { _ in Shield.shared.show() }
      .onReceive(
        NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)
      ) { _ in Shield.shared.hide() }
      .onReceive(
        NotificationCenter.default.publisher(for: UIApplication.didReceiveMemoryWarningNotification)
      ) { _ in
        s.release("MemoryWarning")
        Bus.queue.async { try? Bus.runtime() }
      }
  }
  var content: some View {
    let blocked = s.error != nil || !s.busy.isEmpty
    return ZStack {
      VStack(spacing: 0) {
        if top {
          header
        } else if s.page != .mask {
          HStack {
            Button("返回") { if s.page == .restore { abandon = true } else { s.reset() } }
            Spacer()
            Text(s.target.str("displayTitle")).lineLimit(1)
            if s.page == .restore { Button("换记录") { s.records(choose: true) } }
          }.padding(.horizontal, 16)
          Line()
        }
        if !s.hint.isEmpty {
          HStack {
            Text(s.hint).frame(maxWidth: .infinity, alignment: .leading)
            if s.needsReview && s.page == .mask { Button("重新识别") { s.inspect(force: true) } }
            if s.large { Button("改用模型重扫") { s.inspect(force: true, allow: true) } }
            Button("关闭") { s.hint = "" }
          }.font(.footnote).foregroundStyle(Color.ochre).padding(.horizontal, 16)
            .background(Color.sand, ignoresSafeAreaEdges: [])
        }
        Group {
          switch s.page {
          case .home: home.padding(.horizontal, 16)
          case .mask: MaskView(abandon: $abandon)
          case .restore: RestoreView()
          case .done: Done()
          case .choose: Choice()
          case .records: Records()
          case .settings: Settings()
          case .unlock: Password().padding(.horizontal, 16)
          case .pack: PackView().padding(.horizontal, 16)
          }
        }.frame(maxWidth: .infinity, maxHeight: .infinity)
        if top && !typing {
          Line()
          HStack {
            tab("工作台", .home) { s.page = .home }
            tab("记录", .records) { s.records() }
            tab("设置", .settings) { s.page = .settings }
          }.frame(height: 56)
        }
      }
      .allowsHitTesting(!blocked && !s.updating)
      .accessibilityHidden(blocked)
      if blocked {
        Color.paper.ignoresSafeArea()
        status
      }
    }
  }
  @ViewBuilder var status: some View {
    if let error = s.error {
      let info = error.info
      VStack(spacing: 16) {
        Text(info.str("title")).font(.heading)
        if info.str("code") == "ERR_EMBEDDED_OLE_BLOCKED" {
          Text("文档含内嵌附件，请先用电脑版剥离后再导入手机。")
        } else if info.str("message") != info.str("title") {
          Text(info.str("message"))
        }
        if info.str("code") == "ERR_REVIEW_CANDIDATES" { Text("复查发现新敏感词，请返回重新识别并核对。") }
        Button(error.action.rawValue) { s.resolve(error) }.mainAction()
      }.padding(16).frame(maxWidth: .infinity, maxHeight: .infinity)
    } else if !s.busy.isEmpty {
      VStack(spacing: 16) {
        Text(s.path?.lastPathComponent ?? "素稿").font(.heading)
        ProgressView(value: s.progress)
        Text(s.busy)
        if !s.task.isEmpty {
          Button("取消") { _ = vd_cancel(s.task) }.buttonStyle(PaperButton())
        }
      }.padding(16).frame(maxWidth: .infinity, maxHeight: .infinity)
    }
  }
  func tab(_ title: String, _ page: Page, _ action: @escaping () -> Void) -> some View {
    Button(action: action) {
      Text(title).fontWeight(page == s.page ? .bold : .regular).frame(maxWidth: .infinity)
        .underline(page == s.page)
    }
  }
  var header: some View {
    VStack(spacing: 0) {
      HStack {
        Seal()
        Text("素稿").font(.heading)
        Spacer()
        Button {
          s.panel = .engine
        } label: {
          HStack {
            Circle().fill(Color.pine).frame(width: 7, height: 7)
            Text(s.prefs.str("recognitionMode") == "localLite" ? "均衡识别" : "纯规则").font(.subheadline)
          }
        }
      }.padding(.horizontal, 16).frame(height: 48)
      Line()
    }
  }
  var home: some View {
    VStack(spacing: 8) {
      if !s.target.isEmpty {
        HStack {
          Text("用“" + s.target.str("displayTitle") + "”还原")
          Button("取消") { s.target = [:] }
        }
      }
      ZStack {
        TextEditor(text: $s.text).focused($typing).autocorrectionDisabled().scrollContentBackground(
          .hidden
        ).padding(8)
        if s.text.isEmpty && !typing {
          Canvas { ctx, size in
            var p = Path()
            for i in stride(from: CGFloat.zero, to: max(size.width, size.height), by: 26) {
              p.move(to: .init(x: i, y: 0))
              p.addLine(to: .init(x: i, y: size.height))
              p.move(to: .init(x: 0, y: i))
              p.addLine(to: .init(x: size.width, y: i))
            }
            ctx.stroke(p, with: .color(.seal.opacity(0.10)))
          }.allowsHitTesting(false)
          VStack(spacing: 12) {
            Text("粘贴文字，极速脱敏或还原").font(.heading)
            Text("纯本地不联网，自动识别脱敏或还原").note()
            Paste { s.text = $0 }.frame(width: 140, height: 46).border(Color.ink)
          }
        }
      }.background(Color.sheet).overlay(
        Rectangle().stroke(
          typing ? Color.seal : .line,
          style: StrokeStyle(lineWidth: 1.5, dash: s.text.isEmpty && !typing ? [6, 4] : []))
      ).padding(.top, 16)
      if typing || !s.text.isEmpty {
        HStack {
          Text("\(s.text.count) 字").note()
          Spacer()
          Button("清空") {
            s.text = ""
            force = false
          }
          if typing { Button("收起") { typing = false } }
        }
        if s.text.count > 20000 { Text("超过 2 万字，默认使用纯规则").warning() }
        if s.label && s.target.isEmpty {
          Toggle("改按原文脱敏", isOn: $force)
          if !force { Text("检测到代号，将优先匹配还原").note() }
        }
        Button((s.label && !force) || !s.target.isEmpty ? "自动还原" : "开始识别") {
          typing = false
          s.inspect(force: force && s.label)
        }.mainAction().disabled(s.text.isEmpty)
      }
      if !typing {
        HStack {
          Button("选文件") { s.pick(true) }
          Button(Route.importKey.rawValue) { s.pick(false) }
        }.buttonStyle(PaperButton())
        Button {
          s.panel = .limits
        } label: {
          Label("纯本地不联网 · 不支持 PDF/OCR · 严禁涉密", systemImage: "info.circle").note()
        }
      }
    }
  }
}
