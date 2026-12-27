import QuickLook
import SwiftUI
import XCTest

@testable import VeilDraft

final class FlowTests: XCTestCase {
  @MainActor func wait(_ s: Store) async throws {
    for _ in 0..<600 {
      if !s.working { break }
      try await Task.sleep(nanoseconds: 50_000_000)
    }
    XCTAssertFalse(s.working)
    if let problem = s.error {
      XCTFail(problem.info.str("code") + problem.info.str("title"))
      throw problem
    }
  }
  @MainActor func testRiskActionUsesSheetWidth() throws {
    let store = Store()
    store.mask = ["files": [["risks": [["category": "WordEmbeddedWorkbooks"]]]]]
    let panel = VStack(alignment: .leading, spacing: 12) {
      ReviewPanel(panel: .risk)
    }.environmentObject(store).buttonStyle(Small()).foregroundStyle(Color.ink)
      .background(Color.paper).dynamicTypeSize(.large)
    let renderer = ImageRenderer(content: panel)
    renderer.proposedSize = ProposedViewSize(width: 320, height: nil)
    let image = try XCTUnwrap(renderer.uiImage)
    XCTAssertEqual(image.size.width, 320)
    let shot = XCTAttachment(image: image)
    shot.name = "文档风险处理"
    shot.lifetime = .keepAlways
    add(shot)
  }
  @MainActor func testPasswordMemoryPressureKeepsRecognitionAndPendingFile() {
    let info: Object = ["code": "ERR_MOBILE_MEMORY_EXCEEDED"]
    for command in ["quick_export_key_file", "quick_import_key_file", "pack_inspect_readonly"] {
      let problem = Problem(info, command: command)
      XCTAssertEqual(problem.info.str("code"), info.str("code"))
      XCTAssertTrue(problem.info.str("message").contains("口令"))
      XCTAssertEqual(problem.action, .dismiss)
      guard problem.action == .dismiss else { continue }
      let store = Store()
      let exporting = command == "quick_export_key_file"
      store.page = exporting ? .records : .unlock
      store.prefs = ["recognitionMode": "localLite"]
      let file = exporting ? nil : URL.temporaryDirectory.appendingPathComponent("sample.vdkey")
      store.path = file
      store.failure(problem)
      store.resolve(problem)
      XCTAssertEqual(store.page, exporting ? .records : .unlock)
      XCTAssertEqual(store.path, file)
      XCTAssertEqual(store.prefs.str("recognitionMode"), "localLite")
      XCTAssertTrue(store.busy.isEmpty)
      XCTAssertNil(store.retry)
    }
    XCTAssertEqual(Problem(info, command: "quick_inspect_input").action, .useRuleOnly)
    XCTAssertEqual(
      Problem(["code": "ERR_NER_ENGINE_LOADING"], command: "quick_inspect_input").action,
      .useRuleOnly)
  }
  @MainActor func testPendingAliasChoices() async throws {
    let s = Store()
    s.start()
    try await wait(s)
    s.text = "星河能源有限公司（以下简称“星河”）通知星河办理。"
    s.inspect()
    try await wait(s)
    let alias = try XCTUnwrap(Term.rows(s.mask, s.kept).first { $0.id == "星河" })
    XCTAssertTrue(alias.pending)
    for replace in [false, true] {
      s.edit([alias.change(replace)])
      try await wait(s)
      let row = try XCTUnwrap(Term.rows(s.mask, s.kept).first { $0.id == alias.id })
      XCTAssertFalse(row.pending)
      XCTAssertEqual(row.on, replace)
    }
    s.reset()
  }
  @MainActor func testSelectAllThenExport() async throws {
    let s = Store()
    s.start()
    try await wait(s)
    s.text = "江苏省发展和改革委员会位于江苏省。星河能源有限公司（以下简称“星河”）通知星河办理。"
    s.inspect()
    try await wait(s)
    let terms = Term.rows(s.mask, [])
    XCTAssertTrue(terms.contains { !$0.on })
    s.edit(terms.filter { !$0.on }.map { $0.change(true) })
    try await wait(s)
    s.export()
    try await wait(s)
    XCTAssertEqual(s.page, .done)
    let masked = s.result.str("maskedText")
    XCTAssertFalse(masked.isEmpty || masked.contains("江苏") || masked.contains("星河"))
    s.reset()
  }
  func testResidueReleaseScope() {
    let hits: [Object] = [
      ["allowKey": "A"], ["allowKey": "A"], ["allowKey": " "], ["allowKey": NSNull()],
      ["allowKey": "B", "regionConflict": true], ["allowKey": "C", "isAmount": true],
      ["allowKey": "D", "fromBlocklist": true], ["allowKey": "E"], ["matchedTag": "E"],
    ]
    XCTAssertEqual(residueKeys(hits), ["A"])
    let snippet = "📎青江与青江"
    let text = highlightedResidue(snippet, "青江")
    XCTAssertEqual(String(text.characters), snippet)
    XCTAssertEqual(text.runs.filter { $0.backgroundColor != nil }.count, 2)
  }

  @MainActor func testRegionReview() async throws {
    let s = Store()
    s.start()
    try await wait(s)
    s.text = "江苏省发展和改革委员会位于江苏省。"
    s.inspect()
    try await wait(s)
    s.edit([["action": "toggle", "original": "江苏省", "selected": true]])
    try await wait(s)
    s.export()
    try await wait(s)
    XCTAssertEqual(s.panel, .residue)
    XCTAssertEqual(s.hits.first?.str("original"), "江苏省发展和改革委员会")
    XCTAssertEqual(s.hits.first?.str("allowKey"), "")
    XCTAssertTrue(s.result.isEmpty)
    s.reset()
    XCTAssertTrue(s.hits.isEmpty)
  }
  @MainActor func testStoreRoundTrip() async throws {
    let s = Store()
    s.start()
    try await wait(s)
    XCTAssertEqual(s.prefs.str("recognitionMode"), "localLite")
    XCTAssertEqual(s.prefs.str("retention"), "Days7")
    let original = "甲方星屿零号示例公司向李律师支付1,234.56元。"
    s.text = original
    s.inspect()
    try await wait(s)
    XCTAssertEqual(s.page, .mask)
    if s.engine.str("activeMode") != "localLite" {
      XCTAssertTrue(s.engine.str("degradedReason").contains("内存紧张"))
      XCTAssertFalse(s.hint.isEmpty)
    }
    let row = try XCTUnwrap(Term.rows(s.mask, []).first)
    s.context(row.raw)
    XCTAssertTrue(s.updating)
    XCTAssertTrue(s.busy.isEmpty)
    try await wait(s)
    XCTAssertFalse(s.samples.isEmpty)
    s.edit([row.change(false)])
    XCTAssertTrue(s.updating)
    XCTAssertTrue(s.busy.isEmpty)
    s.edit([row.change(true)])  // Ignore a second tap before the first update returns.
    try await wait(s)
    XCTAssertFalse(try XCTUnwrap(Term.rows(s.mask, s.kept).first { $0.id == row.id }).on)
    s.edit([row.change(true)])
    try await wait(s)
    s.export()
    try await wait(s)
    XCTAssertEqual(s.page, .done)
    let masked = s.result.str("maskedText")
    XCTAssertFalse(masked.isEmpty)
    XCTAssertNotEqual(original, masked)
    XCTAssertTrue(s.result.str("maskedTextForAi").hasPrefix("【脱敏代号说明】"))
    let batch = s.result.obj("batch")
    XCTAssertFalse(batch.str("batchId").isEmpty)
    s.reset()
    s.text = masked
    XCTAssertTrue(s.label)
    s.preview(makeTarget(batch, false))
    try await wait(s)
    XCTAssertEqual(s.page, .restore)
    XCTAssertTrue(s.selected.isEmpty)
    s.export()
    try await wait(s)
    XCTAssertEqual(s.result.str("restoredText"), original)
    s.reset()
    s.manage("quick_delete_batch", ["batchId": batch.str("batchId")])
    try await wait(s)
  }
  @MainActor func testOfficeAndMarkdown() async throws {
    let s = Store()
    s.start()
    try await wait(s)
    let md = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".md")
    try "# 合同\n甲方星屿零号示例公司向李律师支付1,234.56元。".write(to: md, atomically: true, encoding: .utf8)
    defer { try? FileManager.default.removeItem(at: md) }
    var urls = [md]
    for name in ["W01.docx", "X01.xlsx", "synthetic.csv", "synthetic.pptx"] {
      urls.append(
        try XCTUnwrap(Bundle(for: FlowTests.self).url(forResource: name, withExtension: nil)))
    }
    for url in urls {
      let original = try Data(contentsOf: url)
      s.receive(url)
      try await wait(s)
      XCTAssertEqual(s.page, .mask, url.pathExtension)
      s.export()
      try await wait(s)
      let file = try XCTUnwrap(s.result.list("exportedFiles").first)
      XCTAssertTrue(file.yes("residueScanPassed"), url.pathExtension)
      XCTAssertTrue(try Data(contentsOf: url) == original)
      let batch = s.result.obj("batch")
      let out = URL(fileURLWithPath: file.str("outputPath"))
      XCTAssertTrue(QLPreviewController.canPreview(out as NSURL), out.pathExtension)
      let source = FilePreview.Source(out)
      let controller = QLPreviewController()
      XCTAssertEqual(source.previewController(controller, editingModeFor: out as NSURL), .disabled)
      XCTAssertFalse(source.previewController(controller, shouldOpen: url, for: out as NSURL))
      let returned = URL.temporaryDirectory.appendingPathComponent(out.lastPathComponent)
      try FileManager.default.copyItem(at: out, to: returned)
      defer { try? FileManager.default.removeItem(at: returned) }
      s.reset()
      s.target = makeTarget(batch, false)
      s.receive(returned)
      try await wait(s)
      XCTAssertEqual(s.page, .restore, url.pathExtension)
      s.export()
      try await wait(s)
      let restored = try Data(contentsOf: URL(fileURLWithPath: s.result.str("outputPath")))
      XCTAssertFalse(restored.isEmpty)
      if ["md", "csv"].contains(url.pathExtension) {
        XCTAssertTrue(original == restored, url.pathExtension)
      }
      s.reset()
      s.manage("quick_delete_batch", ["batchId": batch.str("batchId")])
      try await wait(s)
    }
  }
  @MainActor func testFileRoundTrip() async throws {
    let s = Store()
    s.start()
    try await wait(s)
    let original = "甲方星屿零号示例公司向李律师支付1,234.56元。"
    let url = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".txt")
    try original.write(to: url, atomically: true, encoding: .utf8)
    defer { try? FileManager.default.removeItem(at: url) }
    s.receive(url)
    try await wait(s)
    XCTAssertEqual(s.page, .mask)
    let privateFile = try XCTUnwrap(s.path)
    XCTAssertTrue(FileManager.default.fileExists(atPath: url.path))
    s.export()
    try await wait(s)
    let file = try XCTUnwrap(s.result.list("exportedFiles").first)
    let output = URL(fileURLWithPath: file.str("outputPath"))
    XCTAssertTrue(QLPreviewController.canPreview(output as NSURL))
    let masked = try String(contentsOf: output, encoding: .utf8)
    XCTAssertNotEqual(original, masked)
    let batch = s.result.obj("batch")
    let returned = URL.temporaryDirectory.appendingPathComponent(output.lastPathComponent)
    try FileManager.default.copyItem(at: output, to: returned)
    defer { try? FileManager.default.removeItem(at: returned) }
    s.reset()
    s.target = makeTarget(batch, false)
    s.receive(returned)
    try await wait(s)
    XCTAssertFalse(FileManager.default.fileExists(atPath: privateFile.path))
    XCTAssertEqual(s.page, .restore)
    s.export()
    try await wait(s)
    XCTAssertEqual(
      try String(contentsOfFile: s.result.str("outputPath"), encoding: .utf8), original)
    s.reset()
    s.manage("quick_delete_batch", ["batchId": batch.str("batchId")])
    try await wait(s)
  }
  func testTransfer() throws {
    let fm = FileManager.default
    let dir = try DeviceSecret.privateDirectory(
      fm.temporaryDirectory.appendingPathComponent(UUID().uuidString))
    defer { try? fm.removeItem(at: dir) }
    XCTAssertTrue(
      try dir.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true)
    let src = dir.appendingPathComponent("a.txt")
    try Data("稿纸".utf8).write(to: src)
    let before = Set(try Transfer.pending())
    XCTAssertEqual(try Transfer.send(src, name: "b.txt", text: true), Int64("稿纸".utf8.count))
    let folder = try XCTUnwrap(Set(try Transfer.pending()).subtracting(before).first)
    let (dst, text) = try Transfer.consume(folder, into: dir)
    XCTAssertTrue(text)
    XCTAssertEqual(try Data(contentsOf: dst), Data("稿纸".utf8))
    XCTAssertFalse(fm.fileExists(atPath: folder.path))
    XCTAssertThrowsError(try Transfer.copy(src, into: dir, name: "b.txt"))
    let link = dir.appendingPathComponent("link.txt")
    try fm.createSymbolicLink(at: link, withDestinationURL: src)
    XCTAssertThrowsError(try Transfer.copy(link, into: dir, name: "c.txt"))
    for name in ["../b.txt", "a/b.txt", "a.pdf", "a.jpg", "a.xlsm", "a.doc", "a\0.txt"] {
      XCTAssertThrowsError(try Transfer.check(name))
    }
    let h = try FileHandle(forWritingTo: src)
    try h.truncate(atOffset: (128 << 20) + 1)
    try h.close()
    XCTAssertThrowsError(try Transfer.copy(src, into: dir, name: "c.txt"))
    XCTAssertFalse(fm.fileExists(atPath: dir.appendingPathComponent("c.txt").path))
  }
  func testTransferredTextEncodings() throws {
    let src = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: src) }
    let text = "测试段落\n第二行"
    for enc in [String.Encoding.utf8, .utf16] {
      try text.write(to: src, atomically: true, encoding: enc)
      XCTAssertEqual(try Transfer.readText(src), text)
    }
    try PropertyListSerialization.data(fromPropertyList: text, format: .binary, options: 0).write(
      to: src)
    XCTAssertEqual(try Transfer.readText(src), text)
    try NSKeyedArchiver.archivedData(withRootObject: text as NSString, requiringSecureCoding: true)
      .write(to: src)
    XCTAssertEqual(try Transfer.readText(src), text)
    try PropertyListSerialization.data(fromPropertyList: [text], format: .binary, options: 0).write(
      to: src)
    XCTAssertThrowsError(try Transfer.readText(src))
  }
  func testSingleFileLimits() throws {
    XCTAssertEqual(try Transfer.check("项目.veildraft-pack"), 64 << 20)
    for ext in Transfer.documents { XCTAssertEqual(try Transfer.check("文件." + ext), 128 << 20) }
  }
  @MainActor func testPrivacy() throws {
    XCTAssertEqual(Route.importKey.rawValue, "导入钥匙或交接包")
    let heading = try XCTUnwrap(UIFont(name: Font.headingName, size: 20))
    let glyphs = CTFontCopyCharacterSet(heading) as CharacterSet
    XCTAssertTrue("素稿已核对记录设置将替换处".unicodeScalars.allSatisfy(glyphs.contains))
    let now = Date()
    let p = Clipboard.options(now)
    XCTAssertEqual(p[.localOnly] as? Bool, true)
    XCTAssertEqual(p[.expirationDate] as? Date, now.addingTimeInterval(120))
    Shield.shared.show()
    XCTAssertTrue(
      UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap {
        $0.windows
      }.contains { !$0.isHidden && $0.windowLevel > .alert })
    Shield.shared.hide()
    let info = try XCTUnwrap(Bundle.main.infoDictionary)
    XCTAssertFalse(info.yes("LSSupportsOpeningDocumentsInPlace"))
    XCTAssertFalse(info.yes("UIFileSharingEnabled"))
    XCTAssertNil(info["ITSAppUsesNonExemptEncryption"])
    XCTAssertNil(info["ITSEncryptionExportComplianceCode"])
    XCTAssertEqual(boundaries.count, 5)
    for statement in boundaries {
      XCTAssertFalse(statement.contains("安卓"))
      XCTAssertFalse(statement.localizedCaseInsensitiveContains("Android"))
    }
    XCTAssertEqual(
      PublicPage.privacy.absoluteString,
      "https://github.com/siegfried-lizch/veildraft/blob/main/docs/PRIVACY.md")
    XCTAssertEqual(
      PublicPage.support.absoluteString,
      "https://github.com/siegfried-lizch/veildraft/blob/main/docs/SUPPORT.md")
    XCTAssertEqual(
      Problem(["code": "ERR_DOCUMENT_RISK", "detail": ["reason": "Overlap"]]).action, .dismiss)
    XCTAssertEqual(
      Problem(["code": "ERR_CONFLICT", "detail": ["reason": "Images"]]).action, .risks)
  }
  @MainActor func testLongAndBlocked() async throws {
    let s = Store()
    s.start()
    try await wait(s)
    s.text = String(repeating: "甲", count: 20001)
    s.inspect()
    try await wait(s)
    XCTAssertTrue(s.large)
    XCTAssertEqual(s.engine.str("activeMode"), "ruleOnly")
    s.reset()
    let files = try XCTUnwrap(s.files)
    let sample = files.appendingPathComponent(UUID().uuidString + ".docx")
    try Data("synthetic".utf8).write(to: sample)
    s.path = sample
    s.failure(Problem(["code": "ERR_EMBEDDED_OLE_BLOCKED", "title": "文档含内嵌附件"]))
    await withCheckedContinuation { c in Bus.queue.async { c.resume() } }
    XCTAssertNil(s.path)
    XCTAssertFalse(FileManager.default.fileExists(atPath: sample.path))
    XCTAssertEqual(s.error?.action, .risks)
  }
  @MainActor func testRejectPreservesOriginal() async throws {
    let file = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".pdf")
    let original = Data("synthetic".utf8)
    try original.write(to: file)
    defer { try? FileManager.default.removeItem(at: file) }
    try await rejectPDF(file)
    XCTAssertEqual(try Data(contentsOf: file), original)
  }
  // Only the system can deliver files to Documents/Inbox on a physical device.
  #if targetEnvironment(simulator)
    @MainActor func testSystemInboxRejectAndClean() async throws {
      let inbox = URL.documentsDirectory.appendingPathComponent("Inbox")
      try FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
      let file = inbox.appendingPathComponent(UUID().uuidString + ".pdf")
      try Data("synthetic".utf8).write(to: file)
      defer { try? FileManager.default.removeItem(at: file) }
      try await rejectPDF(file)
      XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
    }
  #endif
  @MainActor func rejectPDF(_ file: URL) async throws {
    let s = Store()
    s.start()
    try await wait(s)
    s.receive(file)
    try await waitForRejection(s)
    XCTAssertEqual(s.error?.info.str("title"), "手机端暂不支持处理 PDF 文件")
  }
  @MainActor func waitForRejection(_ s: Store) async throws {
    for _ in 0..<100 {
      if s.error != nil { return }
      try await Task.sleep(nanoseconds: 50_000_000)
    }
    throw Transfer.Failure.file
  }
  @MainActor func testBundledHeadingGlyphs() throws {
    let font = try XCTUnwrap(UIFont(name: "VeilDraftSerif-Regular", size: 21))
    let glyphs = CTFontCopyCharacterSet(font) as CharacterSet
    let headings = [
      "一次处理 1 份，请选择", "已收好 1 份文件", "已收好 1 段文字",
      "这种格式暂时处理不了", "文件超过大小限制", "没能收下这份文件",
      "Apache-2.0 · 第三方声明", "「」0123456789", "本次预览会话已失效",
      "正在准备本地识别引擎，请稍候重试", "请先打开并解锁项目", "手机端暂不支持处理 PDF 文件",
    ]
    for title in headings {
      XCTAssertTrue(title.unicodeScalars.allSatisfy(glyphs.contains), title)
    }
  }
  func testLicenseAndKey() throws {
    let first = try DeviceSecret.load()
    XCTAssertEqual(first.count, 32)
    XCTAssertTrue(try first == DeviceSecret.load())
    let file = try XCTUnwrap(
      Bundle.main.url(forResource: "THIRD_PARTY_NOTICES", withExtension: nil))
    let value = try Bus.call("app_read_notices").str("noticesText")
    XCTAssertTrue(try Data(value.utf8) == Data(contentsOf: file))
    XCTAssertTrue(value.contains("Eigen") && value.contains("MPL v2.0"))
    let license = try XCTUnwrap(
      Bundle.main.url(forResource: "OFL", withExtension: "txt", subdirectory: "Typography"))
    XCTAssertTrue(try value.contains(String(contentsOf: license, encoding: .utf8)))
  }
}
