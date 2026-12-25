import Foundation
import os

typealias Object = [String: Any]
extension Dictionary where Key == String, Value == Any {
  func str(_ k: String) -> String { self[k] as? String ?? "" }
  func num(_ k: String) -> Int { self[k] as? Int ?? 0 }
  func yes(_ k: String) -> Bool { self[k] as? Bool ?? false }
  func obj(_ k: String) -> Object { self[k] as? Object ?? [:] }
  func list(_ k: String) -> [Object] { self[k] as? [Object] ?? [] }
}

struct Problem: Error, Identifiable {
  let id = UUID()
  let info: Object
  let action: Route

  init(_ info: Object, command: String = "") {
    let code = info.str("code")
    // 口令操作开始前模型已经卸载，切换识别方式无法腾出更多内存。
    if code == "ERR_MOBILE_MEMORY_EXCEEDED",
      ["quick_export_key_file", "quick_import_key_file", "pack_inspect_readonly"].contains(command)
    {
      self.info = [
        "code": code, "title": "手机当前可用内存不足",
        "message": "请稍后重试并重新输入口令，无需更改识别方式。",
      ]
      action = .dismiss
    } else {
      self.info = info
      action = Route.reasons[info.obj("detail").str("reason")] ?? Route.codes[code] ?? .dismiss
    }
  }
  init(_ title: String) { self.init(["title": title]) }
}

enum Bus {
  static let queue = DispatchQueue(label: "org.veildraft.ios.worker", qos: .userInitiated)
  static func canonical(_ url: URL) throws -> String {
    guard let p = realpath(url.path, nil) else { throw Transfer.Failure.file }
    defer { free(p) }
    return String(cString: p)
  }
  static func start() throws -> Object {
    _ = try DeviceSecret.privateDirectory(URL.documentsDirectory)
    let data = try DeviceSecret.privateDirectory(
      URL.applicationSupportDirectory.appendingPathComponent("Private"))
    let cache = try DeviceSecret.privateDirectory(
      URL.cachesDirectory.appendingPathComponent("Staging"))
    let assets = try canonical(Bundle.main.bundleURL.appendingPathComponent("base-int8"))
    var key = try DeviceSecret.load()
    defer { key.resetBytes(in: 0..<key.count) }
    var result = try call(
      "mobile_init",
      [
        "platform": "ios", "appVersion": "1.0", "dataDir": data.path, "cacheDir": cache.path,
        "nerAssetDir": assets, "availableMemoryMb": available,
      ], secret: key)
    guard result.yes("selfCheckPassed"), result.yes("offlineOnly"),
      !result.obj("quickSettings").yes("memoryOnlyMode")
    else { throw Problem("本机自检未通过") }
    result["files"] = data.appendingPathComponent("files")
    return result
  }
  static var available: Int {
    #if targetEnvironment(simulator)
      return Int(ProcessInfo.processInfo.physicalMemory >> 20)
    #else
      return os_proc_available_memory() >> 20
    #endif
  }
  static func runtime() throws {
    let p = ProcessInfo.processInfo
    let levels = ["Nominal", "Fair", "Serious", "Critical"]
    _ = try call(
      "mobile_update_runtime_state",
      [
        "availableMemoryMb": available, "lowPowerMode": p.isLowPowerModeEnabled,
        "thermalState": levels[min(p.thermalState.rawValue, 3)],
      ])
  }
  @discardableResult static func call(
    _ command: String, _ params: Object = [:], secret: Data? = nil
  ) throws -> Object {
    let id = UUID().uuidString
    var body = try JSONSerialization.data(withJSONObject: params)
    defer { body.resetBytes(in: 0..<body.count) }
    var bytes = Data("{\"v\":1,\"id\":\"\(id)\",\"cmd\":\"\(command)\",\"params\":".utf8)
    bytes.reserveCapacity(bytes.count + body.count + 110)
    defer { bytes.resetBytes(in: 0..<bytes.count) }
    bytes.append(body.dropLast())
    if let key = secret {
      bytes.append(contentsOf: ",\"deviceMasterKeyHex\":\"".utf8)
      let digits = Array("0123456789abcdef".utf8)
      for b in key {
        bytes.append(digits[Int(b >> 4)])
        bytes.append(digits[Int(b & 15)])
      }
      bytes.append(34)
    }
    bytes.append(contentsOf: [125, 125, 0])
    guard let ptr = bytes.withUnsafeBytes({ vd_call($0.bindMemory(to: CChar.self).baseAddress) })
    else { throw Problem("本机处理失败") }
    defer { vd_free(ptr) }
    let data = Data(bytesNoCopy: ptr, count: strlen(ptr), deallocator: .none)
    guard let r = try JSONSerialization.jsonObject(with: data) as? Object, r.num("v") == 1,
      r.str("id") == id
    else { throw Problem("未能确认处理结果") }
    guard r.yes("ok") else { throw Problem(r.obj("error"), command: command) }
    let result = r.obj("data")
    guard result.num("failedFiles") == 0, result.num("failedCount") == 0 else {
      throw Problem("部分文件未清理，请重试")
    }
    return result
  }
}

extension Transfer {
  // Some providers vend a binary property-list string as public.plain-text.
  // Decode only a scalar string, in the containing app after the transfer.
  static func readText(_ url: URL) throws -> String {
    let data = try Data(contentsOf: url, options: .mappedIfSafe)
    if data.starts(with: "bplist00".utf8) {
      let value = try PropertyListSerialization.propertyList(from: data, format: nil)
      if let text = value as? String { return text }
      guard let archive = value as? [String: Any],
        archive["$archiver"] as? String == "NSKeyedArchiver",
        let text = try NSKeyedUnarchiver.unarchivedObject(ofClass: NSString.self, from: data)
          as? String
      else { throw Failure.format }
      return text
    }
    var encoding = String.Encoding.utf8
    return try String(contentsOf: url, usedEncoding: &encoding)
  }
}
