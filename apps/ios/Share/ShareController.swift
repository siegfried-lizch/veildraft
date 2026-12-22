import UIKit
import UniformTypeIdentifiers

final class ShareController: UIViewController {
  private let message = UILabel()
  private let action = UIButton(type: .custom)
  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    let safe = view.safeAreaLayoutGuide.layoutFrame
    message.frame = CGRect(
      x: safe.minX + 16, y: safe.midY - 65, width: max(0, safe.width - 32), height: 68)
    action.frame = CGRect(x: safe.midX - 80, y: safe.midY + 10, width: 160, height: 48)
  }
  override func viewDidLoad() {
    super.viewDidLoad()
    preferredContentSize = CGSize(width: 340, height: 172)
    view.isOpaque = true
    view.backgroundColor = UIColor(red: 246 / 255, green: 242 / 255, blue: 234 / 255, alpha: 1)
    message.numberOfLines = 0
    message.textAlignment = .center
    message.textColor = UIColor(red: 29 / 255, green: 27 / 255, blue: 24 / 255, alpha: 1)
    action.setTitleColor(message.textColor, for: .normal)
    action.isHidden = true
    view.addSubview(message)
    view.addSubview(action)
    let items = (extensionContext?.inputItems as? [NSExtensionItem] ?? []).flatMap {
      $0.attachments ?? []
    }
    if items.count == 1 {
      load(items[0])
    } else if items.isEmpty {
      finish("暂不支持这种文件格式")
    } else {
      label("手机端每次处理 1 份文件，请选择要处理的那一份")
      let menu = action
      menu.setTitle("选择文件", for: .normal)
      menu.menu = UIMenu(
        children: items.enumerated().map { index, item in
          UIAction(title: item.suggestedName ?? "第 \(index+1) 份") { [weak self] _ in
            self?.load(item)
          }
        })
      menu.showsMenuAsPrimaryAction = true
      menu.isHidden = false
    }
  }
  func label(_ s: String) {
    message.text = s
    action.isHidden = true
  }
  func load(_ item: NSItemProvider) {
    label("正在转交…")
    let name = item.suggestedName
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
      finish("暂不支持这种文件格式")
      return
    }
    item.loadFileRepresentation(forTypeIdentifier: type) { [weak self] url, _ in
      do {
        guard let url else { throw Transfer.Failure.file }
        let isText = textOnly
        let filename =
          isText
          ? "文字.txt"
          : (name.flatMap { ($0 as NSString).pathExtension.isEmpty ? nil : $0 }
            ?? url.lastPathComponent)
        try Transfer.send(url, name: filename, text: isText)
        DispatchQueue.main.async { self?.finish("已转交素稿，请打开素稿继续") }
      } catch {
        let msg = (error as? Transfer.Failure)?.errorDescription ?? "转交失败，请重新选择"
        DispatchQueue.main.async { self?.finish(msg) }
      }
    }
  }
  @objc private func complete() {
    action.isEnabled = false
    extensionContext?.completeRequest(returningItems: nil)
  }
  func finish(_ s: String) {
    label(s)
    action.menu = nil
    action.showsMenuAsPrimaryAction = false
    action.setTitle("知道了", for: .normal)
    action.addTarget(self, action: #selector(complete), for: .touchUpInside)
    action.isHidden = false
  }
}
