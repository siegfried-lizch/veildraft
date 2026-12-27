import QuickLook
import SwiftUI

let groups = ["复查新发现", "公司与机构", "人员", "编号与联系方式", "地址与其他", "公共机构", "地区名", "低置信"]
let numeric = ["amount", "ratio", "quantity"]
let labels = ["amount": "金额", "ratio": "比率", "quantity": "其他定量数据"]
let badges = [
  "SuspectedPerson": "疑似人名", "SuspectedOrg": "疑似机构", "SuspectedAlias": "疑似简称",
  "SuspectedAddress": "疑似地址", "SuspectedSecurityName": "疑似证券简称", "SuspectedPublic": "疑似公共机构",
]
struct Term: Identifiable {
  let raw: Object
  let group: Int
  let pending: Bool
  var id: String { raw.str("original") }
  var on: Bool { raw.yes("selected") }
  var tag: String { on ? raw.str("previewTag") : "保留原文" }
  var count: Int { max(raw.num("occurrenceCount"), raw.list("samples").count) }
  func change(_ to: Bool) -> Object { ["action": "toggle", "original": id, "selected": to] }
  static func rows(_ mask: Object, _ kept: Set<String>) -> [Term] {
    var result = [Term]()
    var added = Set<String>()
    let low = mask.list("lowConfidenceCandidates")
    let hints = Dictionary(
      (low + mask.list("candidates")).map { ($0.str("original"), $0) },
      uniquingKeysWith: { a, _ in a })
    let lowWords = Set(low.map { $0.str("original") })
    for e in mask.obj("plan").list("entities") {
      for var t in e.list("terms") where t.num("occurrenceCount") > 0 || !t.list("samples").isEmpty
      {
        let word = t.str("original")
        let c = hints[word] ?? [:]
        let kind = e.str("kind")
        t["entityId"] = e.str("entityId")
        t["kind"] = kind
        t["reviewBadge"] = c.str("reviewBadge")
        var g =
          ["Company": 1, "Organization": 1, "Person": 2, "Identifier": 3, "Region": 6][kind] ?? 4
        if c.yes("isPublicInstitution") { g = 5 }
        if lowWords.contains(word) && c.str("source") == "ModelFusion" { g = 7 }
        if t.list("samples").contains(where: { $0.str("source") == "review" }) { g = 0 }
        let pending =
          t.str("form") == "Short" && word.count <= 2 && !t.yes("confirmed") && !kept.contains(word)
          && g != 5 && g != 6
        if added.insert(word).inserted { result.append(Term(raw: t, group: g, pending: pending)) }
      }
    }
    for t in low where added.insert(t.str("original")).inserted {
      result.append(Term(raw: t, group: 7, pending: false))
    }
    return result
  }
}
extension Store {
  var summary: Object {
    mask.obj("numericSummary").isEmpty ? mask.obj("summary") : mask.obj("numericSummary")
  }
  var risks: [Object] { mask.list("files").flatMap { $0.list("risks") } }
  func context(_ term: Object, more: Bool = false) {
    let offset = more ? samples.count : 0
    let session = mask.str("quickSessionId")
    run(
      "正在核对…", inlineUpdate: true,
      { _ in
        try Bus.call(
          "quick_get_context_samples",
          [
            "quickSessionId": session, "original": term.str("original"), "offset": offset,
            "limit": more ? 20 : 3,
          ])
      }
    ) { r in
      self.current = term
      self.total = r.num("totalOccurrences")
      self.samples = (more ? self.samples : []) + r.list("samples")
      self.panel = .context
    }
  }
}
struct MaskView: View {
  private enum Anchor { case top }
  @EnvironmentObject var s: Store
  @Binding var abandon: Bool
  @State var collapsed: Set<Int> = [6, 7]
  @State var search = ""
  @State var searching = false
  @State var conflicts = [Term]()
  @State var requested = [Term]()
  var rows: [Term] { Term.rows(s.mask, s.kept) }
  func toggle(_ terms: [Term], _ on: Bool) {
    let items = terms.filter { !$0.raw.yes("mandatory") && ($0.on != on || $0.pending) }
    guard !items.isEmpty else { return }
    if on, items.contains(where: { $0.group == 6 }) {
      let linked = rows.filter { pub in
        pub.group == 5 && !pub.on && items.contains(where: { pub.id.contains($0.id) })
      }
      if !linked.isEmpty {
        requested = items
        conflicts = linked
        return
      }
    }
    s.edit(items.map { $0.change(on) })
  }
  func header(_ all: [Term]) -> some View {
    let words = all.filter { $0.on }.reduce(0) { $0 + $1.count }
    let n = numeric.reduce(0) {
      $0
        + (s.mode[$1] == "Pass"
          ? ($1 == "amount" ? s.summary.num("publicAnchorCount") : 0) : s.summary.num($1 + "Count"))
    }
    return HStack(spacing: 0) {
      Button {
        abandon = true
      } label: {
        Image(systemName: "chevron.left")
      }.accessibilityLabel("返回")
      Text("将替换 \(words) 处敏感词" + (n > 0 ? " · \(n) 处数据" : "")).font(
        .sectionTitle
      ).minimumScaleFactor(0.75)
      Spacer()
      Button {
        searching.toggle()
        search = ""
      } label: {
        Image(systemName: "magnifyingglass")
      }.accessibilityLabel("搜索")
      Button("补词") {
        s.current = [:]
        s.panel = .edit
      }
    }.frame(minHeight: 48)
  }
  var body: some View {
    let all = rows
    let pending = all.filter { $0.pending }
    let items = Dictionary(
      grouping: all.filter { search.isEmpty || $0.id.contains(search) || $0.tag.contains(search) },
      by: { $0.pending ? -1 : $0.group })
    let blocked = s.requiresStrip && !s.stripOle
    let action =
      !pending.isEmpty
      ? "还有 \(pending.count) 个简称待确认"
      : blocked ? "请先处理文档风险" : s.path == nil ? "一键脱敏" : "一键导出"
    VStack(spacing: 4) {
      header(all).padding(.horizontal, 16)
      Line().padding(.horizontal, 16)
      if searching {
        TextField("搜索原文或代号", text: $search).padding(8).background(Color.sheet).padding(
          .horizontal, 16)
      }
      ScrollViewReader { proxy in
        ScrollView {
          LazyVStack(spacing: 0, pinnedViews: [.sectionHeaders]) {
            Color.clear.frame(height: 1).id(Anchor.top)
            if let waiting = items[-1] { section(-1, waiting) }
            ForEach(groups.indices, id: \.self) { i in
              if let list = items[i] { section(i, list) }
            }
            if items.isEmpty { Text("未找到词条，可手动补词").padding().note() }
            if numeric.contains(where: { s.summary.num($0 + "Count") > 0 }) {
              Section {
                ForEach(numeric, id: \.self) { k in
                  Button {
                    s.panel = .numbers
                  } label: {
                    HStack {
                      Text(labels[k]!)
                      Text("\(s.summary.num(k+"Count")) 处").note()
                      Spacer()
                      Text(modeNames[s.mode[k]!]!).foregroundStyle(
                        s.mode[k] == "Pass" ? Color.mute : .seal)
                      Image(systemName: "chevron.right").font(.caption)
                    }.padding(.horizontal, 8).frame(minHeight: 48).contentShape(Rectangle())
                  }
                  Dot()
                }
              } header: {
                HStack {
                  Text("数值").font(.sectionTitle)
                  Spacer()
                  Text("点开逐类设置").note()
                }.frame(minHeight: 44).background(Color.paper)
                Line()
              }
            }
          }
          // Invalidate stale lazy rows when a filter shrinks a scrolled list to one match.
          // Keep the scroll view and the row identities stable during edits.
          .id(search)
          .background(Color.sheet).padding(.horizontal, 16)
        }
        .onChange(of: s.reviewTask) { task in
          guard !task.isEmpty else { return }
          search = ""
          searching = false
          collapsed.remove(0)
          withAnimation { proxy.scrollTo(Anchor.top, anchor: .top) }
        }
      }
      if !s.risks.isEmpty {
        Button("文档风险处理") { s.panel = .risk }.warning()
      }
      Line().padding(.horizontal, 16)
      Button(action) { s.export() }.mainAction().padding(.horizontal, 16)
        .disabled(!pending.isEmpty || blocked).padding(.bottom, 4)
    }.alert(
      "同时替换含地名的公共机构？",
      isPresented: Binding(get: { !conflicts.isEmpty }, set: { if !$0 { conflicts = [] } }),
      presenting: conflicts
    ) { linked in
      Button("一起替换") { s.edit((linked + requested).map { $0.change(true) }) }
      Button("取消", role: .cancel) {}
    } message: { linked in
      Text(
        linked.map { $0.id }.joined(separator: "、") + " 含有 "
          + requested.map { $0.id }.joined(separator: "、") + "，不一起替换会被残留检查拦下。")
    }
  }
  func choice(_ term: Term, _ replace: Bool) -> some View {
    let name = replace ? "替换" : "保留"
    let active = !term.pending && replace
    let locked = term.raw.yes("mandatory")
    return Button {
      toggle([term], term.pending ? replace : !term.on)
    } label: {
      Text(name).font(.subheadline.weight(.semibold)).frame(minWidth: 54, minHeight: 46)
        .foregroundStyle(active ? Color.seal : Color.ink)
        .background(active ? Color.wash : Color.sheet)
        .overlay(RoundedRectangle(cornerRadius: 3).stroke(active ? Color.sealLine : Color.line))
    }.disabled(locked)
      .accessibilityLabel(term.id + "，" + (term.pending ? name : "当前" + name))
      .accessibilityHint(locked ? "必须替换" : term.pending ? "" : "轻点切换")
  }
  func section(_ i: Int, _ list: [Term]) -> some View {
    let closed = collapsed.contains(i) && search.isEmpty
    let on = list.contains { !$0.on && !$0.raw.yes("mandatory") }
    return Section {
      if !closed {
        ForEach(list) { t in
          HStack(spacing: 6) {
            Button {
              s.context(t.raw)
            } label: {
              VStack(alignment: .leading, spacing: 4) {
                Text(t.id).fontWeight(.semibold).foregroundStyle(
                  t.on || t.pending ? Color.ink : .mute)
                Text((t.pending ? "两字简称，请确认" : t.tag) + " · \(t.count) 处")
                  .font(.footnote.monospaced())
                  .foregroundStyle(t.pending ? Color.ochre : t.on ? .seal : .mute)
                if !t.pending, let badge = badges[t.raw.str("reviewBadge")] { Text(badge).note() }
              }.frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(
                Rectangle())
            }
            if t.raw.yes("mandatory") { Text("必替").note() }
            if t.pending {
              choice(t, true)
              choice(t, false)
            } else {
              choice(t, t.on)
            }
          }.padding(.horizontal, 8).padding(.vertical, 6)
            .background(t.pending ? Color.sand : .sheet)
          Dot()
        }
      }
    } header: {
      VStack(spacing: 0) {
        HStack(spacing: 4) {
          Text((i < 0 ? "待确认简称" : groups[i]) + "（\(list.count)）").font(.sectionTitle)
          if i >= 5 { Text("默认保留").note() }
          Spacer()
          if i < 0 {
            Button("全替换") { toggle(list, true) }
            Button("全保留") { toggle(list, false) }
          } else {
            Button(on ? "全选" : "取消全选") { toggle(list, on) }
            Button(closed ? "展开" : "收起") {
              if closed { collapsed.remove(i) } else { collapsed.insert(i) }
            }
          }
        }.font(.footnote)
        Line()
      }.background(Color.paper)
    }
  }
}
// One release key covers every occurrence of its tag. A protected occurrence
// must not become selectable through another row with the same tag.
func residueKeys(_ hits: [Object]) -> Set<String> {
  var keys = Set<String>()
  var blocked = Set<String>()
  for hit in hits {
    let key = hit.str("allowKey")
    if key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
      || hit.yes("regionConflict") || hit.yes("fromBlocklist") || hit.yes("isAmount")
    {
      blocked.insert(hit.str("matchedTag"))
      blocked.insert(key)
    } else {
      keys.insert(key)
    }
  }
  return keys.subtracting(blocked)
}

func highlightedResidue(_ snippet: String, _ word: String) -> AttributedString {
  var result = AttributedString()
  guard !word.isEmpty else { return AttributedString(snippet) }
  var rest = snippet[...]
  while let range = rest.range(of: word, options: .literal) {
    result += AttributedString(String(rest[..<range.lowerBound]))
    var match = AttributedString(String(rest[range]))
    match.foregroundColor = .seal
    match.backgroundColor = .sand
    match.inlinePresentationIntent = .stronglyEmphasized
    result += match
    rest = rest[range.upperBound...]
  }
  return result + AttributedString(String(rest))
}

struct ResiduePanel: View {
  @EnvironmentObject var s: Store
  @State private var allow = Set<String>()

  var body: some View {
    let keys = residueKeys(s.hits)
    let chosen = allow.intersection(keys)
    VStack(alignment: .leading, spacing: 12) {
      Text("还有原文未替换").font(.heading)
      Line()
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 12) {
          Text("你选了替换，但下面的词组里还留着原文。点「完成」返回核对页，用「补词」添加完整名称后再导出。")
          if !keys.isEmpty {
            Text("请确认可公开。同一代号会在所有位置放行。").note()
            Toggle("全部确认公开", isOn: Binding(
              get: { chosen == keys }, set: { allow = $0 ? keys : [] }
            )).frame(minHeight: 44)
          }
          ForEach(s.hits.indices, id: \.self) { i in
            let hit = s.hits[i]
            let key = hit.str("allowKey")
            let word = hit.str("original")
            VStack(alignment: .leading, spacing: 8) {
              HStack {
                Text(verbatim: word).font(.headline)
                Spacer()
                Text(verbatim: hit.str("partLabel").isEmpty ? "文档内容" : hit.str("partLabel")).note()
              }
              Text(highlightedResidue(hit.str("snippet"), word))
              if keys.contains(key) {
                Toggle("确认公开 " + key, isOn: Binding(
                  get: { chosen.contains(key) },
                  set: { on in
                    if on { allow.insert(key) } else { allow.remove(key) }
                  }
                )).frame(minHeight: 44)
              } else {
                Text(hit.yes("regionConflict") ? "不能放行，请同时替换公共机构或保留地区名。" : "不能放行，请返回核对。")
                  .warning()
              }
            }.padding(12).background(Color.sheet).border(Color.rule)
          }
        }
      }
      Line()
      Button("放行并重试") { s.export(allow: chosen) }.mainAction()
        .disabled(chosen.isEmpty).padding(.bottom, 8)
    }.tint(.seal)
  }
}

struct ReviewPanel: View {
  @EnvironmentObject var s: Store
  let panel: Panel
  @State var word = ""
  @State var kind = "Company"
  @State var target = ""
  @State var form = "Short"
  @State var scale = false
  var body: some View {
    switch panel {
    case .risk:
      Text("文档风险处理").font(.heading)
      ForEach(s.risks.indices, id: \.self) { i in risk(s.risks[i]) }
      Button("排除此文件") { s.reset() }.buttonStyle(PaperButton())
    case .numbers: numbers
    case .context: context
    case .edit:
      let adding = s.current.isEmpty
      Text(adding ? "补词" : "改词").font(.heading)
      TextField("原文", text: $word).padding(8).background(Color.sheet).onAppear {
        word = s.current.str("original")
        kind = kinds[s.current.str("kind")] == nil ? "Company" : s.current.str("kind")
      }
      Text("多截或少截字时，请直接修改上面的词").note()
      Picker("类别", selection: $kind) {
        ForEach(kinds.keys.sorted(), id: \.self) { k in Text(kinds[k]!).tag(k) }
      }
      Button("确认") {
        s.edit([
          [
            "action": adding ? "add_term" : "rename_full", "original": word,
            "entityId": s.current.str("entityId"), "kind": kind,
          ]
        ])
      }.mainAction().disabled(word.isEmpty)
    case .merge:
      let list = s.mask.obj("plan").list("entities").filter {
        $0.str("entityId") != s.current.str("entityId")
      }
      Picker("归并到", selection: $target) {
        Text("请选择").tag("")
        ForEach(list.indices, id: \.self) { i in
          Text(list[i].str("full")).tag(list[i].str("entityId"))
        }
      }
      Picker("写法", selection: $form) {
        Text("简称").tag("Short")
        Text("英文名").tag("English")
        Text("曾用名").tag("Former")
      }
      Button("归并") {
        s.edit([
          [
            "action": "merge_entities", "sourceEntityId": s.current.str("entityId"),
            "targetEntityId": target, "targetForm": form,
          ]
        ])
      }.mainAction().disabled(target.isEmpty)
    default: EmptyView()
    }
  }
  @ViewBuilder func risk(_ r: Object) -> some View {
    switch r.str("category") {
    case "EmbeddedOle":
      Toggle("剥离附件", isOn: $s.stripOle)
      Text("剥离仅影响导出件，还原时无法找回附件").warning()
    case "ImagesPresent":
      Toggle("保留图片（默认移除）", isOn: $s.images)
      Text("图片中的文字无法识别，请核对后再保留").warning()
    case "WordRevisionsAndComments":
      Toggle("移除修订和作者", isOn: $s.revisions)
      Text("默认保留修订并联动脱敏").note()
    case "WordEmbeddedWorkbooks", "PptEmbeddedWorkbooks": Text("内嵌工作簿将一并脱敏")
    case "PublicAnchorForcedMask": Text("公开基准将强制遮罩")
    case "ExcelFormulaCacheS1": Text("重开表格时将自动重算")
    case "ExistingTokenCollision": Text("原文已有代号，请核对处理方向")
    default: Text("将自动清理文档中的隐藏信息，请核对结果")
    }
  }
  var numbers: some View {
    VStack(alignment: .leading) {
      Text("数值处理设置").font(.heading)
      ForEach(numeric, id: \.self) { k in
        let total = s.summary.num(k + "Count")
        let table = s.summary.num("table" + k.capitalized + "Count")
        Text("\(labels[k]!) \(total) 处 · 正文 \(total-table) · 表格 \(table)")
        if k == "amount" { Text("公开基准强制遮罩 \(s.summary.num("publicAnchorCount")) 处").note() }
        let choices = k == "amount" ? ["Mask", "Scale", "Pass"] : ["Pass", "Mask"]
        ViewThatFits(in: .horizontal) {
          HStack(spacing: 8) {
            ForEach(choices, id: \.self) { v in numberButton(k, v) }
          }
          VStack(spacing: 8) {
            ForEach(choices, id: \.self) { v in numberButton(k, v) }
          }
        }
        Dot()
      }
      Text("表格按推荐列处理，逐列微调请用电脑版").note()
    }.alert("确认使用随机等比缩放？", isPresented: $scale) {
      Button("确认使用") {
        s.settings(["scaleWarningAcknowledged": true]) { s.mode["amount"] = "Scale" }
      }
      Button("改用遮罩", role: .cancel) { s.mode["amount"] = "Mask" }
    } message: {
      Text("软件会为本批金额乘以随机倍数，保留相对比例但存在通过已知公开数值反推的风险。涉及注册资本、面值等公开基准将自动强制遮罩。")
    }
  }
  func numberButton(_ k: String, _ v: String) -> some View {
    let selected = s.mode[k] == v
    return Button {
      if v == "Scale" && !s.prefs.yes("scaleWarningAcknowledged") {
        scale = true
      } else {
        s.mode[k] = v
      }
    } label: {
      Text(modeNames[v]!).font(.body.weight(.semibold)).padding(.horizontal, 8)
        .frame(maxWidth: .infinity, minHeight: 44)
        .foregroundStyle(selected ? Color.white : .ink)
        .background(selected ? Color.seal : .white)
        .clipShape(RoundedRectangle(cornerRadius: 4))
        .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(selected ? Color.seal : .mute))
    }.buttonStyle(.plain).accessibilityAddTraits(selected ? .isSelected : [])
  }
  func marked(_ item: Object, _ after: Bool) -> Text {
    let str = item.str(after ? "afterSnippet" : "beforeSnippet")
    let start = item.num(after ? "afterHighlightStart" : "highlightStart")
    let end = item.num(after ? "afterHighlightEnd" : "highlightEnd")
    var a = AttributedString(str)
    if end > start, let span = Range(NSRange(location: start, length: end - start), in: str),
      let range = Range(span, in: a)
    {
      if after {
        a[range].foregroundColor = Color.seal
        a[range].underlineStyle = .single
      } else {
        a[range].backgroundColor = Color.sand
      }
    }
    return Text(a)
  }
  @ViewBuilder var context: some View {
    Text(s.current.str("original")).font(.heading)
    Text(s.current.str("previewTag")).font(.body.monospaced()).foregroundStyle(Color.seal)
    Text("共 \(s.total) 处，显示前 \(s.samples.count) 处").note()
    ForEach(s.samples.indices, id: \.self) { i in
      let item = s.samples[i]
      VStack(alignment: .leading) {
        Text(item.str("location")).note()
        marked(item, false)
        marked(item, true)
      }.padding(12).background(Color.sheet).border(i == 0 ? Color.seal : .clear)
    }
    if s.samples.count < s.total {
      Button("加载更多") { s.context(s.current, more: true) }.buttonStyle(PaperButton())
    }
    HStack {
      if !s.current.str("entityId").isEmpty {
        Button("改词") { s.panel = .edit }
        Button("归并") { s.panel = .merge }
      }
      Menu("更多") {
        Button("总是放行") { s.rule(["action": "Allow", "term": s.current.str("original")]) }
        Button("总是替换") { s.rule(["action": "Block", "term": s.current.str("original")]) }
      }
    }.buttonStyle(PaperButton())
  }
}
struct RestoreView: View {
  @EnvironmentObject var s: Store
  @State var folded: Set<String> = ["exact"]
  let descriptions = [
    "BareLabel": "漏写方括号的代号", "MergedLabels": "被合并简写的代号", "TranslatedLabel": "被译成英文的代号",
    "UnknownBracketTag": "未登记的代号", "ScaledAmountInferred": "改动后推算的金额",
  ]
  var body: some View {
    let r = s.restore.obj("report")
    VStack(alignment: .leading) {
      Text(stats(r)).font(.sectionTitle).padding(.horizontal, 16)
      if r.num("totalSuspectCount") > s.selected.count {
        Text("尚有疑似项未确认，请核对后使用").warning().padding(.horizontal, 16)
      }
      ScrollView {
        LazyVStack(alignment: .leading) {
          section("suspect", "疑似未还原需核对", r)
          section("variant", "自动修正的格式变体", r)
          section("exact", "精准还原", r)
        }.background(Color.sheet).padding(.horizontal, 16)
      }
      Button("确认还原") { s.export() }.mainAction().padding(.horizontal, 16)
    }
  }
  @ViewBuilder func section(_ k: String, _ title: String, _ r: Object) -> some View {
    let items = r.list(k + "Items")
    if !items.isEmpty {
      Button(title + "（\(items.count)）") {
        if folded.contains(k) { folded.remove(k) } else { folded.insert(k) }
      }.font(.heading)
      Line()
      if !folded.contains(k) {
        ForEach(items.indices, id: \.self) { i in
          let item = items[i]
          Text(item.str("location")).note()
          if k == "suspect" {
            suspect(item)
          } else {
            Text(item.str(k == "exact" ? "tag" : "rawVariant") + " → " + item.str("restoredTo"))
          }
          Dot()
        }
      }
    }
  }
  func suspect(_ item: Object) -> some View {
    let id = item.str("suspectId")
    let can = item.yes("confirmable") && !id.isEmpty && !item.str("suggestedReplacement").isEmpty
    return HStack {
      if can {
        Button {
          if s.selected.contains(id) { s.selected.remove(id) } else { s.selected.insert(id) }
        } label: {
          Image(systemName: s.selected.contains(id) ? "checkmark.square" : "square")
        }.accessibilityLabel("确认写回")
      }
      DisclosureGroup {
        Text(item.str("contextSnippet"))
        Text(can ? "仅在核对无误后勾选，导出时将写回原词。" : "无法唯一确定原词，请导出后人工核对。").note()
      } label: {
        VStack(alignment: .leading) {
          Text(descriptions[item.str("kind")] ?? "请核对").note()
          Text(item.str("matchedText") + " → " + item.str("suggestedReplacement"))
        }
      }
    }
  }
}
func stats(_ r: Object) -> String {
  "精准还原 \(r.num("totalExactCount")) 处 · 自动修正变体 \(r.num("totalVariantCount")) 处 · 需核对 \(r.num("totalSuspectCount")) 处"
}
struct Done: View {
  @EnvironmentObject var s: Store
  @State var ai = true
  @State var expanded = false
  @State var clip: Clipboard?
  @State var copied = false
  @State private var previewing = false
  var restoring: Bool { !s.restore.isEmpty }
  var output: String { s.result.str(restoring ? "restoredText" : "maskedText") }
  var formatted: String { restoring || !ai ? output : s.result.str("maskedTextForAi") }
  var body: some View {
    let r = s.result.obj("report")
    let pending = r.num("totalSuspectCount") > 0
    VStack(spacing: 12) {
      HStack(spacing: 16) {
        Text(pending ? "待核对" : restoring ? "已还原" : "已核对").font(.heading).tracking(4).padding(6)
          .border(.foreground).padding(3).border(.foreground, width: 2).foregroundStyle(
            pending ? Color.ochre : .seal
          ).rotationEffect(.degrees(-6)).fixedSize()
        VStack(alignment: .leading) {
          Text(restoring ? "已完成还原，请核对后使用" : "已完成脱敏，请核对后发送").font(.heading)
          if s.result.yes("publicReleased") {
            Text("已放行公开信息，请核对后发送").font(.caption).foregroundStyle(Color.ochre)
          } else {
            Text(restoring ? stats(r) : "登记词已复查").font(.caption).foregroundStyle(Color.pine)
          }
        }
      }.padding(.vertical, 12).padding(.horizontal, 16)
      if s.path == nil { textActions } else { fileActions.padding(.horizontal, 16) }
    }.padding(.bottom, 8)
  }
  func styled() -> AttributedString {
    var a = AttributedString(output)
    if !restoring, let regex = try? NSRegularExpression(pattern: #"\[[^\]\n]{1,28}\]"#) {
      for m in regex.matches(in: output, range: NSRange(output.startIndex..., in: output)) {
        if let r = Range(m.range, in: output), let span = Range(r, in: a) {
          a[span].foregroundColor = Color.seal
          a[span].font = Font.body.monospaced()
        }
      }
    }
    return a
  }
  @ViewBuilder var textActions: some View {
    ScrollView {
      VStack {
        Text(styled()).lineLimit(expanded ? nil : 12).frame(
          maxWidth: .infinity, alignment: .leading
        )
        .padding(12)
        Button(expanded ? "收起" : "展开全文") { expanded.toggle() }
      }.background(Color.sheet).padding(.horizontal, 16)
    }
    Group {
      if restoring {
        Button("安全复制原文") { clip = Clipboard(output) }.mainAction()
        if let clip {
          TimelineView(.periodic(from: .now, by: 1)) { ctx in
            let left = Int(ceil(clip.until.timeIntervalSince(ctx.date)))
            if left > 0 {
              HStack {
                Text("仅本机可用，2 分钟后自动清空 · 注意输入法云剪贴板风险")
                Button("详情") { s.panel = .limits }
                Text("\(left) 秒")
                Button("立即清空") {
                  clip.clear()
                  self.clip = nil
                }
              }.warning()
            }
          }
        }
      } else {
        Toggle("附带 AI 代号保留说明", isOn: $ai)
        if copied { Text("已复制，可直接粘贴给 AI").note() }
        Button("复制给 AI") {
          UIPasteboard.general.string = formatted
          copied = true
        }.mainAction()
        HStack {
          Button("系统分享") {
            s.shareItem = formatted
            s.panel = .share
          }
          Spacer()
          Button("再脱敏一段") { s.reset() }
        }
      }
    }.padding(.horizontal, 16)
  }
  @ViewBuilder var fileActions: some View {
    let f = restoring ? s.result : s.result.list("exportedFiles").first ?? [:]
    let url = URL(fileURLWithPath: f.str("outputPath"))
    let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
    Text(url.lastPathComponent).font(.headline)
    Text(ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file)).note()
    if !restoring {
      Text("已替换 \(f.num("replacementCount")) 处 · 处理金额 \(f.num("amountProcessedCount")) 处")
    }
    if url.pathExtension.lowercased() == "xlsx" {
      Text("表格公式已在重开时自动重算").foregroundStyle(Color.blueBlack)
    }
    Spacer()
    Button("预览文件") { previewing = true }
      .buttonStyle(PaperButton()).disabled(size == 0)
      .fullScreenCover(isPresented: $previewing) {
        VStack(spacing: 0) {
          HStack {
            Text(url.lastPathComponent).lineLimit(1).truncationMode(.middle)
            Spacer()
            Button("完成") { previewing = false }.buttonStyle(Small())
          }.padding(.horizontal, 16)
          Divider()
          if QLPreviewController.canPreview(url as NSURL) {
            FilePreview(url: url)
          } else {
            Text("系统无法预览此文件").frame(maxWidth: .infinity, maxHeight: .infinity)
          }
        }.background(Color.paper).tint(.seal)
      }
    Button("分享文件") {
      s.shareItem = url
      s.panel = .share
    }.mainAction().disabled(size == 0)
    if !restoring {
      Button("导出还原钥匙") {
        s.keyID = s.result.obj("batch").str("batchId")
        s.panel = .key
      }
    }
    Text("退出或完成处理后自动销毁原文临时副本").note()
  }
}

// Embed the preview without a share toolbar. The exported file stays in the outbox.
struct FilePreview: UIViewControllerRepresentable {
  let url: URL
  final class Source: NSObject, QLPreviewControllerDataSource, QLPreviewControllerDelegate {
    let url: NSURL
    init(_ url: URL) { self.url = url as NSURL }
    func numberOfPreviewItems(in controller: QLPreviewController) -> Int { 1 }
    func previewController(_ controller: QLPreviewController, previewItemAt index: Int)
      -> QLPreviewItem { url }
    func previewController(_ controller: QLPreviewController, editingModeFor item: QLPreviewItem)
      -> QLPreviewItemEditingMode { .disabled }
    func previewController(_ controller: QLPreviewController, shouldOpen url: URL,
      for item: QLPreviewItem) -> Bool { false }
  }
  func makeCoordinator() -> Source { Source(url) }
  func makeUIViewController(context: Context) -> QLPreviewController {
    let controller = QLPreviewController()
    controller.dataSource = context.coordinator
    controller.delegate = context.coordinator
    return controller
  }
  func updateUIViewController(_ controller: QLPreviewController, context: Context) {}
}
