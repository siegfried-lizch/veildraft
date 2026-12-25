import Foundation

enum Transfer {
  static let documents = ["docx", "xlsx", "pptx", "csv", "txt", "md"]
  static let keys = ["vdkey", "veildraft-pack"]
  static let fm = FileManager.default
  enum Failure: Error, LocalizedError {
    case file, group, limit, format, image, pdf
    var errorDescription: String? {
      switch self {
      case .group: return "无法访问转交目录"
      case .limit: return "文件过大，超出手机当前可用内存"
      case .format: return "暂不支持这种文件格式"
      case .image: return "暂不支持识别图片或截图中的文字"
      case .pdf: return "手机端暂不支持处理 PDF 文件"
      case .file: return "无法安全处理文件"
      }
    }
  }

  static func root() throws -> URL {
    guard
      let base = fm.containerURL(forSecurityApplicationGroupIdentifier: "group.org.veildraft.ios")
    else { throw Failure.group }
    var url = base.appendingPathComponent("Transfers", isDirectory: true)
    try fm.createDirectory(at: url, withIntermediateDirectories: true)
    let properties = try url.resourceValues(forKeys: [.isSymbolicLinkKey, .isDirectoryKey])
    guard properties.isDirectory == true, properties.isSymbolicLink == false else {
      throw Failure.group
    }
    var v = URLResourceValues()
    v.isExcludedFromBackup = true
    try url.setResourceValues(v)
    guard try url.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true
    else { throw Failure.group }
    return url
  }

  static func check(_ name: String) throws -> Int64 {
    guard !name.isEmpty, !name.hasPrefix("."), !name.contains("/"), !name.contains("\\"),
      !name.contains("\0"), name.utf8.count <= 240
    else { throw Failure.file }
    let ext = (name as NSString).pathExtension.lowercased()
    if ext == "pdf" { throw Failure.pdf }
    if ["png", "jpg", "jpeg", "heic", "webp", "bmp", "tif", "tiff"].contains(ext) {
      throw Failure.image
    }
    guard (documents + keys).contains(ext) else { throw Failure.format }
    return (ext == "veildraft-pack" ? 64 : 128) << 20
  }

  // Never materialize the whole provider file, even when its declared size is wrong.
  static func copy(_ url: URL, into directory: URL, name: String) throws -> URL {
    let cap = try check(name)
    let fd = open(url.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
    guard fd >= 0 else { throw Failure.file }
    let input = FileHandle(fileDescriptor: fd)
    defer { try? input.close() }
    var info = stat()
    guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG else { throw Failure.file }
    guard info.st_size <= cap else { throw Failure.limit }
    let dst = directory.appendingPathComponent(name)
    let out = open(dst.path, O_CREAT | O_EXCL | O_WRONLY | O_NOFOLLOW, 0o600)
    guard out >= 0 else { throw Failure.file }
    let output = FileHandle(fileDescriptor: out)
    do {
      try fm.setAttributes([.protectionKey: FileProtectionType.complete], ofItemAtPath: dst.path)
      var size: Int64 = 0
      while try autoreleasepool(invoking: { () throws -> Bool in
        guard let data = try input.read(upToCount: 65536), !data.isEmpty else { return false }
        size += Int64(data.count)
        guard size <= cap else { throw Failure.limit }
        try output.write(contentsOf: data)
        return true
      }) {}
      try output.close()
      return dst
    } catch {
      try? output.close()
      try? fm.removeItem(at: dst)
      throw error
    }
  }

  struct Manifest: Codable {
    let name: String
    let text: Bool
  }
  static func send(_ url: URL, name: String, text: Bool) throws -> Int64 {
    let base = try root()
    let stage = base.appendingPathComponent(UUID().uuidString + ".writing")
    try fm.createDirectory(at: stage, withIntermediateDirectories: false)
    do {
      let copyURL = try copy(url, into: stage, name: name)
      let size = try copyURL.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
      let data = try JSONEncoder().encode(Manifest(name: name, text: text))
      try data.write(to: stage.appendingPathComponent("manifest"), options: .completeFileProtection)
      try fm.moveItem(at: stage, to: stage.deletingPathExtension().appendingPathExtension("ready"))
      return Int64(size)
    } catch {
      try? fm.removeItem(at: stage)
      throw error
    }
  }
  static func pending() throws -> [URL] {
    let urls = try fm.contentsOfDirectory(
      at: root(), includingPropertiesForKeys: [.creationDateKey])
    var result = [URL]()
    for url in urls where UUID(uuidString: url.deletingPathExtension().lastPathComponent) != nil {
      let v = try url.resourceValues(forKeys: [
        .creationDateKey, .isSymbolicLinkKey, .isDirectoryKey,
      ])
      guard v.isDirectory == true, v.isSymbolicLink == false else { continue }
      if url.pathExtension == "writing", let created = v.creationDate,
        created.timeIntervalSinceNow < -3600
      {
        try fm.removeItem(at: url)
      } else if url.pathExtension == "ready" {
        result.append(url)
      }
    }
    return result
  }
  static func consume(_ folder: URL, into directory: URL) throws -> (URL, Bool) {
    let manifest = folder.appendingPathComponent("manifest")
    let meta = try manifest.resourceValues(forKeys: [
      .fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey,
    ])
    guard meta.isRegularFile == true, meta.isSymbolicLink == false, (meta.fileSize ?? 4097) <= 4096
    else { throw Failure.file }
    let item = try JSONDecoder().decode(Manifest.self, from: Data(contentsOf: manifest))
    let dst = try copy(folder.appendingPathComponent(item.name), into: directory, name: item.name)
    do { try fm.removeItem(at: folder) } catch {
      try? fm.removeItem(at: dst)
      throw error
    }
    return (dst, item.text)
  }
}
