import SwiftUI

enum PublicPage {
  static let privacy = URL(
    string: "https://github.com/siegfried-lizch/veildraft/blob/main/docs/PRIVACY.md")!
  static let support = URL(
    string: "https://github.com/siegfried-lizch/veildraft/blob/main/docs/SUPPORT.md")!
}

let boundaries = [
  "纯本地离线，绝不联网：所有识别、加密、脱敏与还原均在你的手机本地完成，不连接任何服务器，不上传任何文档、词条或使用记录；应用数据与密钥均已排除云备份。",
  "不支持 PDF 涂黑与截图/扫描件 OCR：移动端仅支持 .docx、.xlsx、.pptx、.csv、.txt、.md 与纯文字。如需处理文字版 PDF 或执行单向涂黑，请使用素稿电脑版，或先复制 PDF 中的文字粘贴到此处处理；截图与拍照图片不会识别其中文字，请勿直接依赖本工具处理图片内容。",
  "严禁用于国家秘密与涉密信息：本工具仅适用于一般商业敏感与常规办公文书的辅助脱敏，严禁用于处理国家秘密、工作秘密或其他法定涉密信息，也不应替代单位规定的保密审查流程。",
  "第三方输入法云剪贴板风险：还原真实原文后，素稿已限制仅本机可用并在 2 分钟后自动清空剪贴板；但部分第三方输入法自带「剪贴板历史」或「云同步」功能，可能在粘贴瞬间记录并上传剪贴板文字。建议处理高敏感还原内容时，优先使用系统自带输入法或关闭输入法云剪贴板同步，或改用文件方式导出。",
  "单位安全管控（企业 MDM）隔离边界：若你的手机或工作微信、钉钉、飞书由单位统一安全管控（企业 MDM / 工作资料隔离），系统可能会禁止将工作文件通过「用其他应用打开」或分享转交给未受管应用。这是单位隔离策略所致，素稿无法也不尝试绕过，遇到此类限制请改回电脑版处理。",
]
let modeNames = ["Scale": "随机等比缩放", "Pass": "保留", "Mask": "遮罩"]
let kinds = [
  "Company": "公司", "Organization": "机构", "Person": "人员", "Identifier": "编号", "Address": "地址",
  "Region": "地区", "Sensitive": "敏感词",
]
let retention = ["OnExit": "关闭即销毁", "Days7": "7 天", "Days30": "30 天", "Manual": "至手动删除"]
func time(_ value: Int) -> String {
  Date(timeIntervalSince1970: Double(value)).formatted(date: .abbreviated, time: .shortened)
}
struct PanelView: View {
  @EnvironmentObject var s: Store
  let panel: Panel
  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      switch panel {
      case .limits:
        Text("使用边界与隐私声明").font(.heading)
        Link(destination: PublicPage.privacy) {
          Label("隐私政策", systemImage: "arrow.up.right.square")
        }
        ForEach(boundaries, id: \.self) {
          Text($0)
          Dot()
        }
      case .engine:
        Text("识别方式").font(.heading)
        Text("纯本地运行，不联网不上传。纯规则速度快，均衡识别额外提示疑似人员、机构、简称、地址、证券简称和公共机构。")
        Text("公文、投行、法律、财会与综合办公文书都可能漏识别，请核对后发送。万字文书建议预留 15 秒，实际耗时依机型而异。超过 2 万字默认使用纯规则。")
        Text(s.engine.str("degradedReason")).note()
      case .notices:
        Text("Apache-2.0 · 第三方声明").font(.heading)
        Text(verbatim: s.notices).font(.caption)
      case .rules: Rules()
      case .key: Password()
      case .share: EmptyView()
      default: ReviewPanel(panel: panel)
      }
    }.frame(maxWidth: .infinity, alignment: .leading)
  }
}
struct Rules: View {
  @EnvironmentObject var s: Store
  @State var term = ""
  @State var remove = ""
  var body: some View {
    Text("全局词表").font(.heading)
    Text("词表加密保存在本机").note()
    TextField("输入词条", text: $term).padding().background(Color.sheet)
    HStack {
      Button("总是放行") {
        s.rule(["term": term, "action": "Allow"])
        term = ""
      }
      Button("总是替换") {
        s.rule(["term": term, "action": "Block"])
        term = ""
      }
    }.disabled(term.isEmpty)
    ForEach(["allow", "block"], id: \.self) { k in
      Text(k == "allow" ? "总是放行" : "总是替换").font(.heading)
      ForEach(s.rules[k] as? [String] ?? [], id: \.self) { word in
        HStack {
          Text(word)
          Spacer()
          Button("移除") { remove = word }.foregroundStyle(Color.blood)
        }
        Dot()
      }
    }
    .alert(
      "从词表移除？", isPresented: Binding(get: { !remove.isEmpty }, set: { if !$0 { remove = "" } }),
      presenting: remove
    ) { word in
      Button("移除", role: .destructive) { s.rule(["term": word, "action": "Remove"]) }
      Button("取消", role: .cancel) {}
    }
  }
}
struct Settings: View {
  @EnvironmentObject var s: Store
  @State var clear = false
  func binding(_ key: String) -> Binding<String> {
    Binding(get: { s.prefs.str(key) }, set: { s.settings([key: $0]) })
  }
  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 10) {
        Text("识别方式").font(.heading)
        Line()
        Text("纯本地运行，不联网不上传").note()
        ForEach(["ruleOnly", "localLite"], id: \.self) { m in
          Button {
            s.settings(["recognitionMode": m])
          } label: {
            HStack {
              Image(systemName: s.prefs.str("recognitionMode") == m ? "checkmark.square" : "square")
              VStack(alignment: .leading) {
                Text(m == "ruleOnly" ? "纯规则" : "均衡识别")
                Text(m == "ruleOnly" ? "秒出省内存 · 仅靠规则，不加载模型" : "兼顾速度与准确度 · 内置 153 MB 本地模型").note()
              }
              Spacer()
            }.padding(12).background(Color.sheet)
          }
        }
        if !s.engine.str("degradedReason").isEmpty {
          Text(s.engine.str("degradedReason")).warning()
        }
        Button("识别说明") { s.panel = .engine }
        Text("默认处理偏好").font(.heading)
        Line()
        HStack {
          Text("记录保留期")
          Spacer()
          Picker("保留期", selection: binding("retention")) {
            ForEach(["OnExit", "Days7", "Days30", "Manual"], id: \.self) { k in
              Text(retention[k]!).tag(k)
            }
          }
        }
        Toggle(
          "默认替换地区名",
          isOn: Binding(
            get: { s.prefs.yes("maskRegionsByDefault") },
            set: { s.settings(["maskRegionsByDefault": $0]) }))
        ForEach(["ratioMode", "quantityMode"], id: \.self) { k in
          HStack {
            Text(k == "ratioMode" ? "比率" : "其他定量数据")
            Spacer()
            Picker("方式", selection: binding(k)) {
              Text("保留").tag("Pass")
              Text("遮罩").tag("Mask")
            }
          }
        }
        Button("全局词表") { s.rule() }
        Text("隐私与安全").font(.heading)
        Line()
        Text("已开启后台底稿遮罩与防云备份")
        Text("还原剪贴板 2 分钟后自动清空").note()
        Text("注意第三方输入法云剪贴板风险").warning()
        Button("销毁全部数据") { clear = true }.foregroundStyle(Color.blood)
          .alert("销毁全部本地数据？", isPresented: $clear) {
            Button("确认销毁", role: .destructive) {
              s.manage("quick_clear_all_batches", ["scope": "All", "includeReadonlyPacks": true])
            }
            Button("取消", role: .cancel) {}
          } message: {
            Text("将清除记录、项目副本、词表、偏好与临时文件，无法撤回。")
          }
        Text("关于素稿").font(.heading)
        Line()
        Button("使用边界") { s.panel = .limits }
        Link(destination: PublicPage.privacy) {
          Label("隐私政策", systemImage: "arrow.up.right.square")
        }
        Link(destination: PublicPage.support) {
          Label("公开支持", systemImage: "arrow.up.right.square")
        }
        Button("第三方声明") {
          s.run("正在读取…", { _ in try Bus.call("app_read_notices") }) { r in
            s.notices = r.str("noticesText")
            s.panel = .notices
          }
        }
        Text("素稿 1.0 · 本机自检通过").note()
      }.padding(.vertical, 12).padding(.horizontal, 16)
    }
  }
}
func makeTarget(_ r: Object, _ project: Bool) -> Object {
  [
    "pack": project ? r : [:], "targetKind": project ? "ReadonlyPack" : "QuickBatch",
    "targetId": r.str(project ? "projectId" : "batchId"),
    "displayTitle": r.str(project ? "projectName" : "displayTitle"),
    "shortCode": r.str("shortCode"), "createdAt": r.num(project ? "importedAt" : "createdAt"),
  ]
}
struct RecordAction: ButtonStyle {
  var danger = false
  @Environment(\.isEnabled) private var enabled
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.font(.subheadline.weight(.medium)).padding(.horizontal, 12)
      .frame(minWidth: 44, minHeight: 44)
      .foregroundStyle(danger ? Color.blood : Color.ink)
      .background(configuration.isPressed ? Color.wash : Color.sheet)
      .overlay(RoundedRectangle(cornerRadius: 3).stroke(danger ? Color.sealLine : Color.line))
      .opacity(enabled ? 1 : 0.5)
  }
}
struct Records: View {
  @EnvironmentObject var s: Store
  @State var deleting = false
  @State var id = ""
  func expiry(_ item: Object) -> String {
    if item.yes("memoryOnly") { return "关闭即毁" }
    let t = item.num("expiresAt")
    guard t > 0 else { return "至手动删除" }
    let d = max(0, Int((Double(t) - Date().timeIntervalSince1970) / 86400))
    return d == 0 ? "今天到期" : "剩 \(d) 天"
  }
  var body: some View {
    VStack(alignment: .leading) {
      HStack(spacing: 0) {
        ForEach([false, true], id: \.self) { p in
          Button {
            s.projects = p
          } label: {
            Text(p ? "导入的项目" : "极速记录").frame(maxWidth: .infinity, minHeight: 44).background(
              s.projects == p ? Color.ink : .paper
            ).foregroundStyle(s.projects == p ? Color.paper : .ink)
          }
        }
      }.border(Color.ink).padding(.horizontal, 16)
      if s.projects { Text("仅用于还原电脑外发的改稿，不修改电脑项目").note().padding(.horizontal, 16) }
      HStack {
        Button(s.projects ? "导入项目包" : "导入钥匙") { s.pick(false) }
        Spacer()
        if !s.projects {
          Button("全部清空") {
            id = ""
            deleting = true
          }.buttonStyle(RecordAction(danger: true)).disabled(s.batches.isEmpty)
        }
      }.buttonStyle(RecordAction()).padding(.horizontal, 16)
      let items = s.projects ? s.packs : s.batches
      if items.isEmpty { Text(s.projects ? "暂无导入的项目" : "暂无极速记录").note().padding(.horizontal, 16) }
      ScrollView {
        LazyVStack(alignment: .leading) {
          ForEach(items.indices, id: \.self) { i in row(items[i], s.projects) }
        }.background(Color.sheet).padding(.horizontal, 16)
      }
    }.padding(.top, 12)
      .alert(s.projects ? "移除本地副本？" : "确认立即销毁本地记录？", isPresented: $deleting) {
        Button("确认销毁", role: .destructive) {
          if id.isEmpty {
            s.manage("quick_clear_all_batches", ["scope": "All"])
          } else if s.projects {
            s.manage("pack_delete_readonly", ["projectId": id])
          } else {
            s.manage("quick_delete_batch", ["batchId": id])
          }
        }
        Button("取消", role: .cancel) {}
      } message: {
        Text("销毁后无法再还原对应批次的脱敏文件，且不可撤回。请确认已不再需要或已导出还原钥匙。")
      }
  }
  func row(_ item: Object, _ project: Bool) -> some View {
    let t = makeTarget(item, project)
    let key = t.str("targetId")
    return VStack(alignment: .leading, spacing: 8) {
      Text(t.str("displayTitle")).font(.headline)
      Text(
        project
          ? "只读还原 · \(item.num("entityCount")) 个词 · \(item.num("batchCount")) 批 · "
            + item.str("exportedByAppVersion")
          : "#" + t.str("shortCode") + " · " + (item.str("inputKind") == "Text" ? "文字" : "单文件")
            + " · " + (modeNames[item.str("amountMode")] ?? "") + " · " + expiry(item)
      ).font(.footnote.monospaced())
      Text(time(t.num("createdAt"))).note()
      HStack {
        Button(key == s.highlight ? "现在去还原" : project ? "用此项目还原" : "用此记录还原") {
          s.target = t
          s.page = .home
        }
        if !project {
          Button("导出还原钥匙") {
            s.keyID = key
            s.panel = .key
          }
        }
      }.buttonStyle(RecordAction())
      HStack {
        Spacer()
        Button(project ? "移除本地副本" : "立即销毁") {
          id = key
          deleting = true
        }.foregroundStyle(Color.blood)
      }.buttonStyle(RecordAction(danger: true))
      Dot()
    }.padding(8).background(key == s.highlight ? Color.wash : .sheet)
  }
}
struct Password: View {
  @EnvironmentObject var s: Store
  @State var value = ""
  var body: some View {
    let export = !s.keyID.isEmpty
    let project = s.path?.pathExtension.lowercased() == "veildraft-pack" && !export
    VStack(alignment: .leading, spacing: 16) {
      Text(export ? "导出还原钥匙" : project ? "导入电脑项目包（只读）" : "导入还原钥匙").font(.heading)
      Text(export ? "请为钥匙设置临时口令，建议口令与钥匙分开传递。" : "请输入导出时设置的口令。")
      Text(project ? "手机端仅用于还原，不修改电脑项目" : "请勿将钥匙和脱敏文件发在同一聊天窗口").warning()
      SecureField("口令", text: $value).padding().background(Color.sheet)
      Button(export ? "生成并分享" : project ? "验证并导入" : "确认导入") {
        s.password(value)
        value = ""
      }.mainAction().disabled(value.isEmpty)
    }
  }
}
struct PackView: View {
  @EnvironmentObject var s: Store
  @State var overwrite = false
  var body: some View {
    VStack(spacing: 16) {
      Text(s.pack.str("projectName")).font(.heading)
      Text(
        "\(s.pack.num("entityCount")) 个词 · \(s.pack.num("batchCount")) 批 · "
          + s.pack.str("exportedByAppVersion"))
      Text("手机端仅用于还原，不修改电脑项目").warning()
      Button("导入供还原") {
        if s.pack.yes("alreadyImported") { overwrite = true } else { s.importPack() }
      }.mainAction()
    }.alert("覆盖此项目本地副本？", isPresented: $overwrite) {
      Button("覆盖", role: .destructive) { s.importPack() }
      Button("取消", role: .cancel) {}
    }
  }
}
struct Choice: View {
  @EnvironmentObject var s: Store
  var body: some View {
    ScrollView {
      VStack(alignment: .leading) {
        Text(s.matches.isEmpty ? "请选择对应记录或导入钥匙" : "请选择匹配记录").font(.heading)
        if !s.batchChoice.isEmpty {
          Text("请选择对应的项目外发批次").font(.heading)
          ForEach(s.batchChoice.indices, id: \.self) { i in
            Button("第 \(i+1) 批") { s.preview(s.target, batch: s.batchChoice[i]) }
          }
        }
        let all =
          s.matches + s.batches.map { makeTarget($0, false) } + s.packs.map { makeTarget($0, true) }
        ForEach(all.indices, id: \.self) { i in
          let item = all[i]
          Button {
            s.preview(item)
          } label: {
            VStack(alignment: .leading) {
              Text(item.str("displayTitle") + " " + item.str("shortCode"))
              Text(time(item.num("createdAt")) + " " + item.str("basisLabel")).note()
            }
          }
          Dot()
        }
        Button(Route.importKey.rawValue) { s.pick(false) }
        Button("按原文脱敏") { s.inspect(force: true) }
      }.frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 16)
    }
  }
}
