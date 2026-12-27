import SwiftUI
import UniformTypeIdentifiers

enum Page { case home, mask, restore, choose, done, records, settings, unlock, pack }
enum Panel: String, Identifiable {
  case limits, engine, rules, notices, risk, residue, numbers, context, edit, merge, share, key
  var id: String { rawValue }
}

@MainActor final class Store: ObservableObject {
  @Published var page = Page.home
  @Published var panel: Panel?
  @Published var busy = ""
  @Published private(set) var updating = false
  var working: Bool { updating || !busy.isEmpty }
  @Published var progress = 0.0
  @Published var error: Problem?
  @Published var hint = ""
  @Published var text = ""
  @Published var path: URL?
  @Published var prefs: Object = [:]
  @Published var engine: Object = [:]
  @Published var mask: Object = [:]
  @Published var restore: Object = [:]
  @Published var result: Object = [:]
  @Published var pack: Object = [:]
  @Published var target: Object = [:]
  @Published var rules: Object = [:]
  @Published var batches = [Object]()
  @Published var packs = [Object]()
  @Published var matches = [Object]()
  @Published var mode = ["amount": "Mask", "ratio": "Pass", "quantity": "Pass"]
  @Published var images = false
  @Published var stripOle = false
  @Published var hits = [Object]()
  @Published var reviewTask = ""
  @Published var revisions = false
  @Published var large = false
  @Published var documents = false
  @Published var picking = false
  @Published var selected = Set<String>()
  @Published var notices = ""
  @Published var keyID = ""
  @Published var task = ""
  @Published var highlight = ""
  @Published var projects = false
  @Published var current: Object = [:]
  @Published var samples = [Object]()
  @Published var total = 0
  @Published var kept = Set<String>()
  @Published var needsReview = false
  @Published var batchChoice = [String]()
  var files: URL?
  var shareItem: Any = ""
  var retry: (() -> Void)?
  var incoming = [URL]()
  var checkGroup = false
  var expiry: Task<Void, Never>?
  var source: Object {
    if let path { return ["kind": "Files", "paths": [path.path]] }
    return ["kind": "Text", "text": text]
  }
  var label: Bool {
    text.range(
      of: #"[\[［【〔]\s*(?:(?:公司|机构|人员|标识|地址|地区|敏感词)[A-Z]{1,3}[^\]］】〕\n]{0,8}|金额\d{1,5})\s*[\]］】〕]"#,
      options: .regularExpression) != nil
  }
  var canReceive: Bool {
    files != nil && !working && panel == nil && error == nil && !picking
      && [.home, .records, .settings].contains(page) && text.isEmpty
  }
  func run(
    _ title: String = "正在处理…", long: Bool = false, replay: Bool = true,
    inlineUpdate: Bool = false, retryAction: (() -> Void)? = nil,
    _ work: @escaping (String) throws -> Object, then: @escaping (Object) -> Void
  ) {
    guard !working else { return }
    if inlineUpdate { updating = true } else { busy = title }
    progress = 0
    let id = UUID().uuidString
    task = long ? id : ""
    let token = UIApplication.shared.beginBackgroundTask { _ = vd_cancel(id) }
    if long {
      Task {
        while task == id {
          try? await Task.sleep(nanoseconds: 160_000_000)
          guard task == id else { break }
          let p = await Task.detached {
            try? Bus.call("task_poll_progress", ["taskId": id]).obj("progress")
          }.value
          if task == id, let p, !p.str("label").isEmpty {
            busy = p.str("label")
            progress = Double(p.num("current")) / Double(max(1, p.num("total")))
          }
        }
      }
    }
    Bus.queue.async {
      let response = Result { try work(id) }
      DispatchQueue.main.async {
        if token != .invalid { UIApplication.shared.endBackgroundTask(token) }
        if inlineUpdate { self.updating = false } else { self.busy = "" }
        self.task = ""
        self.retry = nil
        switch response {
        case .success(let data): then(data)
        case .failure(let e):
          let problem =
            (e as? Problem) ?? Problem((e as? Transfer.Failure)?.errorDescription ?? "无法安全处理文件")
          if problem.action == .retry && replay {
            self.retry = retryAction ?? { [weak store = self] in
              store?.run(title, long: long, inlineUpdate: inlineUpdate, work, then: then)
            }
          }
          self.failure(problem)
        }
        self.drain()
      }
    }
  }
  func failure(_ problem: Problem) {
    error = problem
    panel = nil
    let code = problem.info.str("code")
    if code == "ERR_EMBEDDED_OLE_BLOCKED"
      || (path != nil && page == .home && code != "ERR_QUICK_BATCH_AMBIGUOUS"
        && problem.action != .retry
        && problem.action != .useRuleOnly)
    {
      reset()
    }
    if code == "ERR_QUICK_BATCH_AMBIGUOUS", let ids = target.obj("pack")["batchIds"] as? [String] {
      batchChoice = ids
      page = .choose
    }
  }
  func resolve(_ p: Problem) {
    error = nil
    switch p.action {
    case .home: reset()
    case .retry: if let retry { retry() } else if files == nil { start() } else { hint = "请重新操作" }
    case .review:
      needsReview = true
      if p.info.str("code") == "ERR_REVIEW_CANDIDATES" || p.info.obj("detail").yes("rescanRequired")
      {
        hint = "复查发现新敏感词，请重新识别并核对"
      } else {
        hint = "请核对原文与替换选择"
      }
    case .risks: if page == .mask { panel = .risk } else { pick(true) }
    case .rescan: if path != nil || !text.isEmpty { inspect(force: page == .mask) }
    case .importKey: pick(false)
    case .useRuleOnly:
      settings(["recognitionMode": "ruleOnly"]) { if self.page == .home { self.inspect() } }
    case .dismiss: break
    }
    drain()
  }
  func start() {
    guard files == nil else { return }
    run("正在自检…", { _ in try Bus.start() }) { r in
      self.files = r["files"] as? URL
      self.prefs = r.obj("quickSettings")
      self.engine = r.obj("nerEngine")
      self.checkGroup = true
    }
  }
  func release(_ reason: String) {
    Bus.queue.async { _ = try? Bus.call("mobile_release_model", ["reason": reason]) }
  }
  func clean(_ scope: String = "All") {
    Bus.queue.async {
      do { try Bus.call("mobile_cleanup_temp", ["scope": scope]) } catch {
        DispatchQueue.main.async { self.error = Problem("部分文件未清理，请重试") }
      }
    }
  }
  func reset(_ next: Page = .home) {
    clean()
    stripOle = false
    hits = []
    reviewTask = ""
    needsReview = false
    batchChoice = []
    current = [:]
    samples = []
    kept = []
    page = next
    text = ""
    path = nil
    panel = nil
    mask = [:]
    restore = [:]
    result = [:]
    target = [:]
    matches = []
    pack = [:]
    selected = []
    hint = ""
    large = false
    keyID = ""
    shareItem = ""
    retry = nil
    drain()
  }
  func pick(_ docs: Bool) {
    documents = docs
    picking = true
  }
  func drain() {
    guard canReceive else { return }
    if !incoming.isEmpty {
      receive(incoming.removeFirst())
      return
    }
    guard checkGroup, let files else { return }
    checkGroup = false
    run(
      "正在检查收文…",
      { _ in
        let list = try Transfer.pending()
        guard let first = list.first else { return [:] }
        let (url, plain) = try Transfer.consume(first, into: files)
        if plain {
          let text = Result { try Transfer.readText(url) }
          try FileManager.default.removeItem(at: url)
          return ["text": try text.get(), "more": list.count > 1]
        }
        return ["url": url, "more": list.count > 1]
      }
    ) { r in
      self.checkGroup = r.yes("more")
      if let url = r["url"] as? URL {
        self.open(url)
      } else if let text = r["text"] as? String {
        self.page = .home
        self.text = text
        if !text.isEmpty { self.inspect() }
      }
    }
  }
  func receive(_ url: URL) {
    guard let files, url.isFileURL else { return }
    run(
      "正在接收文件…", replay: false,
      { _ in
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let inbox = URL.documentsDirectory.appendingPathComponent("Inbox")
        let owned =
          (try? Bus.canonical(inbox)).map { parent in
            (try? Bus.canonical(url.deletingLastPathComponent())) == parent
          } ?? false
        var copy: Result<URL, Error>?
        var problem: NSError?
        NSFileCoordinator().coordinate(
          readingItemAt: url, options: .withoutChanges, error: &problem
        ) { local in
          copy = Result { try Transfer.copy(local, into: files, name: url.lastPathComponent) }
        }
        if owned, (try? url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true {
          do { try FileManager.default.removeItem(at: url) } catch {
            if case .success(let temporary) = copy {
              try? FileManager.default.removeItem(at: temporary)
            }
            throw Problem("收文副本未清理，请重试")
          }
        }
        guard let copy else { throw Transfer.Failure.file }
        return ["url": try copy.get()]
      }
    ) { r in if let url = r["url"] as? URL { self.open(url) } }
  }
  func open(_ url: URL) {
    path = url
    page = .home
    if Transfer.keys.contains(url.pathExtension.lowercased()) { page = .unlock } else { inspect() }
  }
  func inspect(force: Bool = false, allow: Bool = false) {
    if !target.isEmpty && !force {
      preview(target)
      return
    }
    let source = source
    expiry?.cancel()
    run(
      "正在识别…", long: true,
      { id in
        try Bus.runtime()
        var p: Object = [
          "source": source, "taskId": id, "allowLargeTextModel": allow, "supportsOleReview": true,
        ]
        if force { p["forceFlow"] = "Mask" }
        return try Bus.call("quick_inspect_input", p)
      }
    ) { r in
      self.engine = r.obj("nerEngine")
      self.large = r.yes("modelSkippedDueToLength")
      self.hint =
        self.large
        ? "正文超过 2 万字，已用纯规则快速识别"
        : r.yes("lowMemoryDegraded") ? "内存紧张，已自动改用纯规则" : self.engine.str("degradedReason")
      self.needsReview = false
      if let blocked = r.obj("mask").list("files").map({ $0.obj("blockingError") }).first(where: {
        !$0.isEmpty
      }) {
        self.failure(Problem(blocked))
        return
      }
      if r.str("detectedFlow") == "Mask" {
        self.kept = []
        self.mask = r.obj("mask")
        self.images = false
        self.revisions = false
        self.restore = [:]
        self.target = [:]
        self.mode = [
          "amount": "Mask", "ratio": self.prefs.str("ratioMode") == "Mask" ? "Mask" : "Pass",
          "quantity": self.prefs.str("quantityMode") == "Mask" ? "Mask" : "Pass",
        ]
        self.stripOle = false
        self.page = .mask
        if self.requiresStrip { self.panel = .risk }
      } else if r.str("detectedFlow") == "Restore" {
        let m = r.obj("restore")
        self.matches = m.list("candidates")
        if m.str("resolution") == "UniqueHighConfidence", let first = self.matches.first {
          self.preview(first)
        } else {
          self.page = .choose
        }
      } else {
        self.reset()
        self.error = Problem("暂不支持这种文件格式")
      }
    }
  }
  func preview(_ item: Object, batch: String? = nil) {
    target = item
    let source = source
    run(
      "正在核对…", long: true,
      { id in
        try Bus.runtime()
        var params: Object = [
          "source": source, "taskId": id, "targetKind": item.str("targetKind"),
          "targetId": item.str("targetId"),
        ]
        params["projectBatchId"] = batch
        return try Bus.call("quick_preview_restore", params)
      }
    ) { r in
      self.batchChoice = []
      self.selected = []
      self.restore = r
      self.target = item
      self.page = .restore
    }
  }
  func edit(_ changes: [Object]) {
    guard !working, !changes.isEmpty else { return }
    panel = nil
    let m = mask
    run(
      "正在更新…", replay: false, inlineUpdate: true,
      { _ in
        var plan = m.obj("plan")
        for var p in changes {
          p["scanSessionId"] = m.str("quickSessionId")
          p["planVersion"] = plan.num("planVersion")
          plan = try Bus.call("mask_plan_update", p)
        }
        return plan
      }
    ) { r in
      self.kept.formUnion(changes.filter { $0.str("action") == "toggle" }.map { $0.str("original") })
      self.mask["plan"] = r
      if !r.obj("mergedInto").isEmpty {
        self.hint = "已合并到“" + r.obj("mergedInto").str("original") + "”"
      }
    }
  }
  var requiresStrip: Bool { risks.contains { $0.str("category") == "EmbeddedOle" } }

  func export(allow: Set<String> = []) {
    guard !working else { return }
    panel = nil
    hits = []
    let stripOle = stripOle
    let m = mask
    let mode = mode
    let images = images
    let revisions = revisions
    let restoring = page == .restore
    let save: Object = [
      "quickRestoreSessionId": restore.str("quickRestoreSessionId"),
      "confirmedSuspectIds": Array(selected),
    ]
    run(
      restoring ? "正在还原…" : "正在复查…", long: !restoring,
      retryAction: { [weak self] in self?.export() },
      { id in
        if restoring { return try Bus.call("quick_save_restored", save) }
        let policies = m.list("files").map { f -> Object in
          var p: Object = [
            "fileId": f.str("fileId"),
            "imagePolicy": images ? "KeepImagesConfirmed" : "RemoveAllImages",
            "revisionPolicy": revisions ? "StripRevisionsAndAuthors" : "MaskRevisionsKeepTrack",
          ]
          if f.list("risks").contains(where: { $0.str("category") == "PptEmbeddedWorkbooks" }) {
            p["pptEmbeddedWorkbookPolicy"] = "MaskEmbeddedWorkbooks"
          }
          if stripOle { p["olePolicy"] = "StripEmbeddedOle" }
          return p
        }
        do {
          return try Bus.call(
            "quick_export_masked",
            [
              "quickSessionId": m.str("quickSessionId"), "taskId": id,
              "planVersion": m.obj("plan").num("planVersion"), "amountMode": mode["amount"]!,
              "ratioMode": mode["ratio"]!, "quantityMode": mode["quantity"]!,
              "scaleRiskConfirmed": mode["amount"] == "Scale", "filePolicies": policies,
              "confirmedPublicResidueAllow": Array(allow),
              "excludedOriginals": [], "includedPublicOriginals": [], "prependAiNotice": true,
            ])
        } catch let problem as Problem {
          let detail = problem.info.obj("detail")
          guard
            ["ERR_REVIEW_CANDIDATES", "ERR_RESIDUE_DETECTED"].contains(problem.info.str("code")),
            let version = detail["planVersion"] as? Int
          else { throw problem }
          let review = try Bus.call(
            "quick_get_export_review",
            [
              "quickSessionId": m.str("quickSessionId"), "taskId": id, "planVersion": version,
            ])
          guard !review.obj("plan").isEmpty || !review.list("hits").isEmpty else { throw problem }
          return ["review": review, "taskId": id]
        }
      }
    ) { r in
      if let review = r["review"] as? Object {
        if let plan = review["plan"] as? Object {
          self.mask["plan"] = plan
          self.reviewTask = r.str("taskId")
          self.hint = "复查发现新敏感词，请确认后再导出"
        } else {
          self.hits = review.list("hits")
          self.panel = .residue
        }
        return
      }
      self.result = r
      self.page = .done
      self.hint = ""
      self.clean("Inbox")
      self.expiry = Task {
        try? await Task.sleep(nanoseconds: 60_000_000_000)
        if !Task.isCancelled { self.release("IdleTimeout") }
      }
    }
  }
  func settings(_ patch: Object, then: @escaping () -> Void = {}) {
    run("正在处理…", { _ in try Bus.call("app_update_settings", patch) }) { r in
      self.prefs = r.obj("settings")
      self.engine = r.obj("nerEngine")
      then()
    }
  }
  func records(choose: Bool = false) {
    run(
      "正在处理…",
      { _ in
        [
          "b": try Bus.call("quick_list_batches").list("batches"),
          "p": try Bus.call("pack_list_readonly").list("packs"),
        ]
      }
    ) { r in
      self.batches = r.list("b")
      self.packs = r.list("p")
      self.page = choose ? .choose : .records
    }
  }
  func manage(_ cmd: String, _ args: Object) {
    run(replay: false, { _ in try Bus.call(cmd, args) }) { _ in
      if args.yes("includeReadonlyPacks") {
        self.rules = [:]
        self.batches = []
        self.packs = []
        self.reset()
        self.settings([:])
      } else {
        self.records()
      }
    }
  }
  func rule(_ args: Object = [:]) {
    run(
      "正在处理…",
      { _ in
        if !args.isEmpty { try Bus.call("rules_quick_upsert", args) }
        return try Bus.call("rules_get_global")
      }
    ) { r in
      self.rules = r
      if self.page == .settings {
        self.panel = .rules
      } else {
        self.panel = nil
        self.inspect(force: true)
      }
    }
  }
  func password(_ value: String) {
    let key = keyID
    let path = path
    let persist = prefs.str("retention") != "OnExit"
    panel = nil
    let project = path?.pathExtension.lowercased() == "veildraft-pack" && key.isEmpty
    run(
      "正在解密校验，约需 1–3 秒", long: project, replay: false,
      { id in
        if !key.isEmpty {
          return try Bus.call("quick_export_key_file", ["batchId": key, "password": value])
        }
        guard let path else { throw Transfer.Failure.file }
        if project {
          return try Bus.call(
            "pack_inspect_readonly", ["taskId": id, "path": path.path, "password": value])
        }
        return try Bus.call(
          "quick_import_key_file", ["path": path.path, "password": value, "persistToDisk": persist])
      }
    ) { r in
      if !key.isEmpty {
        self.shareItem = URL(fileURLWithPath: r.str("outputPath"))
        self.panel = .share
      } else if project {
        self.pack = r
        self.page = .pack
      } else {
        self.imported(r.obj("batch").str("batchId"), false)
      }
    }
  }
  func imported(_ id: String, _ project: Bool) {
    highlight = id
    projects = project
    reset(.records)
    records()
  }
  func importPack() {
    let p = pack
    run(
      replay: false,
      { _ in
        try Bus.call(
          "pack_import_readonly",
          [
            "packSessionId": p.str("packSessionId"),
            "overwriteSameProject": p.yes("alreadyImported"),
          ])
      }
    ) { _ in self.imported(p.str("projectId"), true) }
  }
}
