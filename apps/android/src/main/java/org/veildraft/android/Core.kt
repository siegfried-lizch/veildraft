package org.veildraft.android

import android.app.ActivityManager
import android.content.Context
import android.os.PowerManager
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties.*
import android.util.AtomicFile
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONObject

typealias Obj = JSONObject

fun obj(vararg entries: Pair<String, Any?>) =
    Obj().apply { entries.forEach { put(it.first, it.second) } }

fun Obj.s(k: String) = if (isNull(k)) "" else getString(k)

fun Obj.o(k: String) = optJSONObject(k) ?: Obj()

fun Obj.n(k: String) = optInt(k, 0)

fun Obj.b(k: String) = optBoolean(k, false)

fun Obj.list(k: String) =
    optJSONArray(k)?.let { a -> List(a.length()) { a.getJSONObject(it) } }.orEmpty()

fun Obj.strings(k: String) =
    optJSONArray(k)?.let { a -> List(a.length()) { a.getString(it) } }.orEmpty()

class Failure private constructor(private val detail: Obj?, message: String) : Exception(message) {
    constructor(error: Obj) : this(error, error.s("title"))

    constructor(title: String) : this(null, title)

    val error
        get() = detail ?: obj("title" to message)
}

fun fail(title: String): Nothing = throw Failure(title)

object Core {
    init {
        System.loadLibrary("onnxruntime")
        System.loadLibrary("veildraft_mobile")
        System.loadLibrary("bridge")
    }

    private external fun call(bytes: ByteArray): ByteArray

    external fun cancel(id: ByteArray): Int

    fun send(command: String, params: Obj = Obj(), master: ByteArray? = null): Obj {
        // The key never becomes an immutable JVM String. Reserve the last field for its hex bytes.
        if (master != null) params.put("deviceMasterKeyHex", "0".repeat(64))
        val wire =
            obj("v" to 1, "id" to command, "cmd" to command, "params" to params)
                .toString()
                .encodeToByteArray()
        val reply =
            try {
                if (master != null) {
                    check(master.size == 32)
                    val field = "\"deviceMasterKeyHex\":\"".encodeToByteArray()
                    val index =
                        wire.indices.first { i ->
                            i + field.size <= wire.size &&
                                field.indices.all { wire[i + it] == field[it] }
                        }
                    val start = index + field.size
                    check((start until start + 64).all { wire[it] == 48.toByte() })
                    for (i in 0 until 64) {
                        val half = master[i / 2].toInt() shr (if (i % 2 == 0) 4 else 0)
                        wire[start + i] = "0123456789abcdef"[half and 15].code.toByte()
                    }
                }
                call(wire)
            } finally {
                wire.fill(0)
            }
        val envelope =
            try {
                Obj(reply.decodeToString())
            } finally {
                reply.fill(0)
            }
        if (!envelope.b("ok")) throw Failure(envelope.getJSONObject("error"))
        check(envelope.n("v") == 1 && envelope.s("id") == command)
        return envelope.getJSONObject("data")
    }

    @Synchronized
    fun init(ctx: Context): Obj {
        val data = File(ctx.noBackupFilesDir, "store").apply { mkdirs() }
        val model = File(ctx.noBackupFilesDir, "base-int8").apply { mkdirs() }
        for (name in listOf("int8.onnx", "tokenizer.json", "manifest.json")) {
            val dest = File(model, name)
            if (
                !dest.isFile ||
                    dest.lastModified() <
                        ctx.packageManager.getPackageInfo(ctx.packageName, 0).lastUpdateTime
            ) {
                val part = File(model, "$name.part")
                ctx.assets.open("base-int8/$name").use { input ->
                    part.outputStream().use { input.copyTo(it, 65536) }
                }
                check(part.renameTo(dest))
            }
        }
        val p =
            memory(ctx)
                .put("platform", "android")
                .put("appVersion", "1.0.0")
                .put("dataDir", data.canonicalPath)
                .put("cacheDir", ctx.cacheDir.canonicalPath)
                .put("nerAssetDir", model.canonicalPath)
        val master = unwrap(ctx)
        return try {
            send("mobile_init", p, master)
        } finally {
            master.fill(0)
        }
    }

    fun memory(ctx: Context): Obj {
        val m = ActivityManager.MemoryInfo()
        ctx.getSystemService(ActivityManager::class.java).getMemoryInfo(m)
        val power = ctx.getSystemService(PowerManager::class.java)
        val thermal = if (android.os.Build.VERSION.SDK_INT >= 29) power.currentThermalStatus else 0
        return obj(
            "availableMemoryMb" to (m.availMem shr 20),
            "lowPowerMode" to power.isPowerSaveMode,
            "thermalState" to
                when {
                    thermal >= 4 -> "Critical"
                    thermal >= 3 -> "Serious"
                    else -> "Nominal"
                },
        )
    }

    private fun unwrap(ctx: Context): ByteArray {
        val alias = "veildraft.device.v1"
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val blob = AtomicFile(File(ctx.noBackupFilesDir, "wrapped"))
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        val existing = store.getKey(alias, null) as? SecretKey
        if (blob.baseFile.exists() || File(blob.baseFile.path + ".bak").exists()) {
            val sealed = blob.readFully()
            check(existing != null && sealed.size == 60)
            cipher.init(Cipher.DECRYPT_MODE, existing, GCMParameterSpec(128, sealed, 0, 12))
            return cipher.doFinal(sealed, 12, 48)
        }
        // Never rotate a missing wrapping key over an existing workspace.
        check(File(ctx.noBackupFilesDir, "store").listFiles()?.isEmpty() == true)
        val key =
            existing
                ?: KeyGenerator.getInstance(KEY_ALGORITHM_AES, "AndroidKeyStore").run {
                    init(
                        KeyGenParameterSpec.Builder(alias, PURPOSE_ENCRYPT or PURPOSE_DECRYPT)
                            .setKeySize(256)
                            .setBlockModes(BLOCK_MODE_GCM)
                            .setEncryptionPaddings(ENCRYPTION_PADDING_NONE)
                            .build()
                    )
                    generateKey()
                }
        cipher.init(Cipher.ENCRYPT_MODE, key)
        val raw = ByteArray(32).also(SecureRandom()::nextBytes)
        try {
            val out = blob.startWrite()
            try {
                out.write(cipher.iv)
                out.write(cipher.doFinal(raw))
                blob.finishWrite(out)
            } catch (e: Exception) {
                blob.failWrite(out)
                throw e
            }
            return raw
        } catch (e: Exception) {
            raw.fill(0)
            throw e
        }
    }
}
