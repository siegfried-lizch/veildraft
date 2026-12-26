import UIKit
import UniformTypeIdentifiers

final class ShareController: UIViewController {
  private let ink = UIColor(red: 29 / 255, green: 27 / 255, blue: 24 / 255, alpha: 1)
  private let mute = UIColor(red: 98 / 255, green: 90 / 255, blue: 79 / 255, alpha: 1)
  private let seal = UIColor(red: 179 / 255, green: 38 / 255, blue: 30 / 255, alpha: 1)
  private let card = UIView()
  private var overflow: UIScrollView?
  private var rows = [UIView]()
  private var choices = [NSItemProvider]()

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = UIColor.black.withAlphaComponent(0.22)
    card.backgroundColor = UIColor(red: 246 / 255, green: 242 / 255, blue: 234 / 255, alpha: 1)
    card.layer.cornerRadius = 12
    card.layer.maskedCorners = [.layerMinXMinYCorner, .layerMaxXMinYCorner]
    view.addSubview(card)
    let items = (extensionContext?.inputItems as? [NSExtensionItem] ?? []).flatMap {
      $0.attachments ?? []
    }
    if items.count == 1 {
      load(items[0])
    } else if items.isEmpty {
      reject(nil, .format)
    } else {
      choices = items
      title("一次处理 1 份，请选择")
      label("没选的不会被读取")
      for (index, item) in items.enumerated() {
        // Some hosts omit suggestedName. Only use type metadata until the user picks a file.
        let ext = item.registeredTypeIdentifiers.lazy.filter { $0 != UTType.fileURL.identifier }
          .compactMap { UTType($0)?.preferredFilenameExtension }.first
        let fallback = "第 \(index + 1) 份文件" + (ext.map { " · " + $0.uppercased() } ?? "")
        button(item.suggestedName ?? fallback, index: index)
      }
      let cancel = UIButton(type: .custom)
      cancel.setTitle("取消", for: .normal)
      cancel.setTitleColor(ink, for: .normal)
      cancel.setTitleColor(mute, for: .highlighted)
      cancel.titleLabel?.font = .preferredFont(forTextStyle: .headline)
      cancel.addTarget(self, action: #selector(cancelSelection), for: .touchUpInside)
      append(cancel)
    }
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    let safe = view.safeAreaLayoutGuide.layoutFrame
    let width = max(1, safe.width - 40)
    var y: CGFloat = 20
    for row in rows {
      let height = row.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
      let h = row is UIButton ? max(48, ceil(height) + 8) : row is UILabel ? ceil(height) : 1
      row.frame = CGRect(x: 20, y: y, width: width, height: h)
      y += h + 12
    }
    let fullHeight = y + 8 + view.safeAreaInsets.bottom
    let visible = min(fullHeight, view.bounds.maxY - safe.minY)
    let frame = CGRect(
      x: safe.minX, y: view.bounds.maxY - visible, width: safe.width, height: visible)
    if fullHeight > visible {
      if overflow == nil {
        let scroll = UIScrollView()
        scroll.contentInsetAdjustmentBehavior = .never
        view.addSubview(scroll)
        scroll.addSubview(card)
        overflow = scroll
      }
      overflow?.frame = frame
      card.frame = CGRect(x: 0, y: 0, width: safe.width, height: fullHeight)
      overflow?.contentSize = card.bounds.size
    } else {
      if let scroll = overflow {
        view.addSubview(card)
        scroll.removeFromSuperview()
        overflow = nil
      }
      card.frame = frame
    }
  }

  private func append(_ row: UIView) {
    rows.append(row)
    card.addSubview(row)
  }

  private func title(_ text: String) {
    clearCard()
    label(
      text,
      font: UIFont(name: "VeilDraftSerif-Regular", size: 21) ?? UIFont(
        name: "HiraMinProN-W6", size: 21) ?? .boldSystemFont(ofSize: 21))
    view.setNeedsLayout()
  }

  private func label(_ text: String, font: UIFont? = nil) {
    let label = UILabel()
    label.text = text
    label.numberOfLines = 0
    label.textColor = font == nil ? mute : ink
    label.font = font ?? .preferredFont(forTextStyle: .subheadline)
    append(label)
  }

  private func button(_ text: String, index: Int? = nil) {
    let primary = index == nil
    let button = UIButton(type: .custom)
    button.setTitle(primary ? text : "  " + text + "  ", for: .normal)
    button.accessibilityLabel = text
    button.setTitleColor(mute, for: .highlighted)
    button.setTitleColor(primary ? .white : ink, for: .normal)
    button.titleLabel?.font = .preferredFont(forTextStyle: .headline)
    button.titleLabel?.lineBreakMode = .byTruncatingMiddle
    button.backgroundColor = primary ? seal : .white
    button.layer.cornerRadius = 3
    if !primary {
      button.layer.borderWidth = 1
      button.layer.borderColor = mute.withAlphaComponent(0.4).cgColor
      button.contentHorizontalAlignment = .leading
    }
    if let index {
      button.tag = index
      button.addTarget(self, action: #selector(selectFile), for: .touchUpInside)
    } else {
      button.addTarget(self, action: #selector(complete), for: .touchUpInside)
    }
    append(button)
  }

  private func file(_ name: String?, _ detail: String) {
    func rule(_ color: UIColor) {
      let line = UIView()
      line.backgroundColor = color
      append(line)
    }
    rule(ink)
    if let name { label(name, font: .preferredFont(forTextStyle: .headline)) }
    label(detail)
    rule(mute.withAlphaComponent(0.35))
  }

  @objc private func cancelSelection() {
    // Selection and cancellation share the same one-shot list of unloaded providers.
    guard !choices.isEmpty else { return }
    choices.removeAll()
    view.isUserInteractionEnabled = false
    extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
  }

  @objc private func selectFile(_ sender: UIButton) {
    guard choices.indices.contains(sender.tag) else { return }
    let item = choices[sender.tag]
    choices.removeAll()
    load(item)
  }

  private func clearCard() {
    rows.forEach { $0.removeFromSuperview() }
    rows.removeAll()
    overflow?.contentOffset = .zero
  }

  private func load(_ item: NSItemProvider) {
    clearCard()
    label("正在转交…")
    view.setNeedsLayout()
    let name = item.suggestedName
    if let name, !(name as NSString).pathExtension.isEmpty {
      do { _ = try Transfer.check(name) } catch {
        reject(name, error as? Transfer.Failure ?? .file)
        return
      }
    }
    let textOnly =
      item.hasItemConformingToTypeIdentifier(UTType.plainText.identifier)
      && (name as NSString?)?.pathExtension.isEmpty != false
      && !item.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier)
    guard
      let type = item.registeredTypeIdentifiers.first(where: {
        UTType($0)?.conforms(to: textOnly ? .plainText : .data) == true
          && $0 != UTType.fileURL.identifier
      })
    else {
      reject(name, .format)
      return
    }
    item.loadFileRepresentation(forTypeIdentifier: type) { [weak self] url, _ in
      let filename =
        textOnly
        ? "文字.txt"
        : (name.flatMap { ($0 as NSString).pathExtension.isEmpty ? nil : $0 }
          ?? url?.lastPathComponent)
      do {
        guard let url, let filename else { throw Transfer.Failure.file }
        let bytes = try Transfer.send(url, name: filename, text: textOnly)
        DispatchQueue.main.async {
          self?.received(filename, text: textOnly, bytes: bytes)
        }
      } catch {
        let reason = error as? Transfer.Failure ?? .file
        DispatchQueue.main.async { self?.reject(filename, reason) }
      }
    }
  }

  private func received(_ name: String, text: Bool, bytes: Int64) {
    title(text ? "已收好 1 段文字" : "已收好 1 份文件")
    let size: String
    if bytes < 1024 {
      size = "\(bytes) 字节"
    } else if bytes < 1 << 20 {
      size = "\((bytes + 1023) / 1024) KB"
    } else {
      let tenths = (bytes * 10 + (1 << 19)) >> 20
      size = "\(tenths / 10).\(tenths % 10) MB"
    }
    file(name, (name as NSString).pathExtension.uppercased() + " · " + size)
    label("只存在这台手机里。打开素稿就会接着处理。")
    button("好")
  }

  private func reject(_ name: String?, _ error: Transfer.Failure) {
    switch error {
    case .pdf, .image, .format: title("这种格式暂时处理不了")
    case .limit: title("文件超过大小限制")
    default: title("没能收下这份文件")
    }
    var reason = error.errorDescription ?? "转交失败，请重新选择"
    if error == .pdf { reason = "手机端不支持 PDF，请用电脑版" }
    if error == .limit, let name, let cap = try? Transfer.check(name) {
      reason = "此类文件最大支持 \(cap >> 20) MB，请缩小后再试"
    }
    file(name, reason)
    button("知道了")
  }

  @objc private func complete() {
    view.isUserInteractionEnabled = false
    extensionContext?.completeRequest(returningItems: nil)
  }
}
