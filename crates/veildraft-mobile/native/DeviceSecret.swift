import Foundation
import Security

enum DeviceSecret {
    enum Failure: Error {
        case keychain(OSStatus)
        case malformedKey
        case backupExclusion
        case invalidDirectory
    }

    static func privateDirectory(_ directory: URL) throws -> URL {
        var root = directory.resolvingSymlinksInPath()
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try root.setResourceValues(values)
        guard try root.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true else {
            throw Failure.backupExclusion
        }
        // Foundation may spell the container as /var/... even after resolving
        // symlinks. Rust checks each ancestor, so pass the POSIX path after creation.
        guard let path = realpath(root.path, nil) else { throw Failure.invalidDirectory }
        defer { free(path) }
        return URL(fileURLWithPath: String(cString: path), isDirectory: true)
    }

    /// Run off the UI thread. Wipe the result and the serialized request after vd_call.
    static func load() throws -> Data {
        let item: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "org.veildraft.mobile",
            kSecAttrAccount as String: "device.v1",
            kSecAttrSynchronizable as String: false
        ]
        var query = item
        query[kSecReturnData as String] = true
        var value: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &value)
        if status == errSecSuccess {
            guard let key = value as? Data, key.count == 32 else { throw Failure.malformedKey }
            return key
        }
        guard status == errSecItemNotFound else { throw Failure.keychain(status) }
        var key = Data(count: 32)
        let random = key.withUnsafeMutableBytes { buffer in
            SecRandomCopyBytes(kSecRandomDefault, buffer.count, buffer.baseAddress!)
        }
        guard random == errSecSuccess else { throw Failure.keychain(random) }
        var fields = item
        fields[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        fields[kSecValueData as String] = key
        let saved = SecItemAdd(fields as CFDictionary, nil)
        guard saved == errSecSuccess else { throw Failure.keychain(saved) }
        return key
    }
}
