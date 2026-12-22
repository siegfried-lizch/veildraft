package org.veildraft.android

import android.content.*
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import androidx.core.content.IntentCompat
import androidx.core.content.edit
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.util.UUID

val documents = setOf("docx", "xlsx", "pptx", "csv", "txt", "md")
val keys = setOf("vdkey", "veildraft-pack")

fun validName(name: String) =
    name.isNotBlank() &&
        name == name.trim() &&
        !name.startsWith('.') &&
        name.toByteArray().size <= 210 &&
        name.none { it.isISOControl() || it in "/\\:*?\"<>|\u202A\u202B\u202D\u202E" }

fun boundedCopy(input: InputStream, output: OutputStream, limit: Long, cancelled: () -> Boolean) {
    val buffer = ByteArray(65536)
    var total = 0L
    try {
        while (true) {
            if (cancelled()) fail("已取消当前操作")
            val n = input.read(buffer)
            if (n < 0) break
            total += n
            if (total > limit) fail("文件过大，请改用电脑版处理")
            output.write(buffer, 0, n)
        }
    } finally {
        buffer.fill(0)
    }
}

fun incoming(i: Intent): List<Uri> {
    val clips = i.clipData
    val streams =
        when (i.action) {
            Intent.ACTION_VIEW -> listOfNotNull(i.data)
            Intent.ACTION_SEND ->
                listOfNotNull(
                    IntentCompat.getParcelableExtra(i, Intent.EXTRA_STREAM, Uri::class.java)
                )
            Intent.ACTION_SEND_MULTIPLE ->
                IntentCompat.getParcelableArrayListExtra(i, Intent.EXTRA_STREAM, Uri::class.java)
                    .orEmpty()
            else -> return emptyList()
        }
    return (streams + List(clips?.itemCount ?: 0) { clips!!.getItemAt(it).uri }.filterNotNull())
        .distinct()
}

fun Context.title(uri: Uri): String {
    if (uri.scheme != "content" || uri.authority?.substringAfterLast('@') == "$packageName.results")
        fail("请从文件管理器选取文档")
    return contentResolver
        .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use {
            if (it.moveToFirst())
                it.getString(it.getColumnIndexOrThrow(OpenableColumns.DISPLAY_NAME))
            else null
        }
        ?.also { if (!validName(it)) fail("文件名无效，请改名后重试") } ?: fail("无法读取文件，请用选文件重新打开")
}

fun Context.receive(uri: Uri, mode: String, cancelled: () -> Boolean): File {
    val name = title(uri)
    val ext = name.substringAfterLast('.', "").lowercase()
    when (ext) {
        "pdf" -> fail("手机端暂不支持处理 PDF 文件")
        "jpg",
        "jpeg",
        "heic",
        "webp",
        "bmp",
        "png",
        "tif",
        "tiff" -> fail("暂不支持识别图片或截图中的文字")
        !in (when (mode) {
            "key" -> keys
            "doc" -> documents
            else -> documents + keys
        }) -> fail("暂不支持这种文件格式")
    }
    val root = File(cacheDir.canonicalFile, "inbox")
    val dest = File(root, name)
    check(root.isDirectory && dest.canonicalFile == dest && dest.createNewFile())
    try {
        val limit = (if (ext == "veildraft-pack") 64L else 128L) shl 20
        contentResolver.openInputStream(uri)?.use { input ->
            dest.outputStream().use { boundedCopy(input, it, limit, cancelled) }
        } ?: fail("无法打开文档，请重新选择")
        return dest
    } catch (e: Exception) {
        dest.delete()
        throw e
    }
}

fun Context.share(file: File?, text: String = "") {
    val send = Intent(Intent.ACTION_SEND)
    if (file == null) {
        send.type = "text/plain"
        send.putExtra(Intent.EXTRA_TEXT, text)
    } else {
        check(file.isFile && file.canonicalFile.startsWith(File(cacheDir.canonicalFile, "outbox")))
        val uri = FileProvider.getUriForFile(this, "$packageName.results", file)
        send.type =
            MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase())
                ?: "application/octet-stream"
        send.putExtra(Intent.EXTRA_STREAM, uri)
        send.clipData = ClipData.newRawUri("素稿", uri)
        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    startActivity(Intent.createChooser(send, "分享"))
}

// Persist only a random ownership marker and deadline. Android may deny background
// access, so check again on focus. Never inspect clipboard text to expire a clip.
class Clipboard(ctx: Context) {
    private val mgr = ctx.getSystemService(ClipboardManager::class.java)
    private val prefs = ctx.getSharedPreferences("expiry", 0)

    fun paste() =
        mgr.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString().orEmpty()

    fun write(value: String, sensitive: Boolean) {
        val id = UUID.randomUUID().toString()
        val clip = ClipData.newPlainText("素稿", value)
        clip.description.extras =
            PersistableBundle().apply {
                putString("owner", id)
                if (sensitive)
                    putBoolean(
                        if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE
                        else "android.content.extra.IS_SENSITIVE",
                        true,
                    )
            }
        mgr.setPrimaryClip(clip)
        if (sensitive)
            prefs.edit {
                putString("id", id)
                putLong("until", System.currentTimeMillis() + 120000)
            }
        else prefs.edit { clear() }
        if (sensitive)
            android.os
                .Handler(android.os.Looper.getMainLooper())
                .postDelayed(
                    { if (prefs.getString("id", null) == id) runCatching { expire() } },
                    120000,
                )
    }

    fun expire(force: Boolean = false): Int {
        val id = prefs.getString("id", null) ?: return 0
        val left = prefs.getLong("until", 0) - System.currentTimeMillis()
        if (left > 0 && !force) return ((left + 999) / 1000).toInt()
        val description = mgr.primaryClipDescription ?: return -1
        if (description.extras?.getString("owner") == id) {
            if (Build.VERSION.SDK_INT >= 28) mgr.clearPrimaryClip()
            else mgr.setPrimaryClip(ClipData.newPlainText("", ""))
        }
        prefs.edit { clear() }
        return 0
    }
}
