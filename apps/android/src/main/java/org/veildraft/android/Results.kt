package org.veildraft.android

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

fun fileSize(bytes: Long): String =
    when {
        bytes >= 1_048_576 -> String.format(java.util.Locale.ROOT, "%.1f MB", bytes / 1_048_576.0)
        bytes > 0 -> "${(bytes - 1) / 1024 + 1} KB"
        else -> "0 KB"
    }

fun Obj.date(k: String) =
    Instant.ofEpochSecond(optLong(k, 0))
        .atZone(ZoneId.systemDefault())
        .format(DateTimeFormatter.ofPattern("MM-dd HH:mm"))

fun Obj.title() =
    s("displayTitle").ifBlank { s("projectName") } +
        s("shortCode").let { if (it.isEmpty()) " · 只读还原" else "  #" + it }

fun Obj.target() =
    if (has("projectId"))
        obj(
            "displayTitle" to s("projectName"),
            "targetKind" to "ReadonlyPack",
            "targetId" to s("projectId"),
        )
    else obj("displayTitle" to title(), "targetKind" to "QuickBatch", "targetId" to s("batchId"))

@Composable
fun Matches(d: Desk, pick: (String) -> Unit) = Stack {
    val items = d.scan.o("restore").list("candidates")
    Title(if (items.isEmpty()) "未匹配到外发记录" else "请选择对应的外发记录", size = 20)
    items.forEach {
        Act(it.title(), Modifier.fillMaxWidth()) { d.pick(it) }
        Note(it.date("createdAt") + " · " + it.s("basisLabel"))
    }
    Act("换记录") { d.history(true) }
    Act(IMPORT_ACTION) { pick("key") }
    Act("按原文脱敏") { d.rescan(true) }
}

fun Obj.confirmable() =
    b("confirmable") && s("suspectId").isNotEmpty() && s("suggestedReplacement").isNotEmpty()

@Composable
fun Restore(d: Desk) {
    val report = d.preview.o("report")
    val suspect = report.list("suspectItems")
    val count = suspect.count { it.confirmable() }
    var exact by remember { mutableStateOf(false) }
    val names =
        mapOf(
            "BareLabel" to "漏写方括号的代号",
            "MergedLabels" to "被合并简写的代号",
            "TranslatedLabel" to "被译成英文的代号",
            "UnknownBracketTag" to "未登记的代号",
            "ScaledAmountInferred" to "改动后推算的金额",
        )
    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Title(d.preview.o("matchedTarget").title())
            Title(
                "精准还原 " +
                    report.n("totalExactCount") +
                    " 处 · 自动修正变体 " +
                    report.n("totalVariantCount") +
                    " 处 · 需核对 " +
                    suspect.size +
                    " 处"
            )
            Note(
                when {
                    suspect.isEmpty() -> "代号已全部还原"
                    count == 0 -> "${suspect.size} 处需人工核对，软件不改动"
                    d.confirmed.isEmpty() -> "$count 处可勾选确认，其余保持原样"
                    else -> "已确认 ${d.confirmed.size} 处，另 ${suspect.size-d.confirmed.size} 处保持原样"
                },
                if (suspect.isEmpty()) Pine else Ochre,
            )
        }
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth().background(Sheet),
            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (suspect.isNotEmpty()) item { Title("疑似未还原需核对", Ochre) }
            items(suspect) { s ->
                val id = s.s("suspectId")
                var expanded by remember(s) { mutableStateOf(false) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (s.confirmable())
                        Checkbox(
                            id in d.confirmed,
                            { d.confirmed = if (it) d.confirmed + id else d.confirmed - id },
                        )
                    Column(
                        Modifier.weight(1f).clickable { expanded = !expanded }.heightIn(min = 54.dp)
                    ) {
                        Note(s.s("location") + " · " + names[s.s("kind")].orEmpty(), Ochre)
                        Body(
                            s.s("matchedText") +
                                " → " +
                                s.s("suggestedReplacement").ifEmpty { "保留原文" }
                        )
                        if (expanded) {
                            Body(s.s("contextSnippet"))
                            Note(s.s("hint"))
                            Note(
                                if (s.confirmable()) "核对无误后勾选，还原时将写回原词。"
                                else s.s("unconfirmableReason").ifBlank { "请导出后人工核对。" }
                            )
                        }
                    }
                }
                HorizontalDivider(color = Rule)
            }
            if (report.n("totalVariantCount") > 0) item { Title("自动修正的格式变体") }
            items(report.list("variantItems")) {
                Body(it.s("rawVariant") + " → " + it.s("restoredTo"))
            }
            item { Act(if (exact) "收起精准项" else "展开精准项") { exact = !exact } }
            if (exact)
                items(report.list("exactItems")) { Body(it.s("tag") + " → " + it.s("restoredTo")) }
        }
        Act("确认还原", Modifier.padding(horizontal = 16.dp).fillMaxWidth(), true) { d.export() }
    }
}

@Composable
fun Done(d: Desk) {
    val ctx = LocalContext.current
    val outputPath = d.output.s("outputPath")
    var preview by remember(outputPath) { mutableStateOf(false) }
    if (preview) FilePreview(outputPath) { preview = false }
    val restore = d.restoring
    val result = d.result
    val report = result.o("report")
    val remain = report.n("totalSuspectCount")
    val color = if (remain > 0) Ochre else Seal
    var ai by remember { mutableStateOf(true) }
    var expanded by remember { mutableStateOf(false) }
    val value = result.s(if (restore) "restoredText" else "maskedText")
    val share = if (ai && !restore && !d.isFile) result.getString("maskedTextForAi") else value
    fun send(file: File? = null) {
        runCatching { ctx.share(file, share) }.onFailure { toast(ctx, "无法分享，请重试") }
    }
    Column(
        Modifier.fillMaxSize().padding(vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            Modifier.padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(
                Modifier.rotate(-6f)
                    .border(2.dp, color)
                    .padding(4.dp)
                    .border(1.dp, color)
                    .padding(6.dp)
            ) {
                Title(if (remain > 0) "待核对" else if (restore) "已还原" else "已核对", color)
            }
            Column {
                Title(if (restore) "已完成还原，请核对后使用" else "已完成脱敏，请核对后发送", size = 20)
                Note(
                    if (restore) "精准还原 " + report.n("totalExactCount") + " 处 · 待核对 $remain 处"
                    else if (result.b("publicReleased")) "已放行公开信息，请核对后发送"
                    else "登记词已复查",
                    if (remain > 0 || result.b("publicReleased")) Ochre else Pine,
                )
            }
        }
        Box(Modifier.padding(horizontal = 16.dp)) { Line() }
        Box(Modifier.weight(1f)) {
            if (d.isFile)
                Stack {
                    val f = File(d.output.s("outputPath"))
                    Title(f.name)
                    Note(fileSize(f.length()))
                    if (!restore) {
                        Body("已替换 " + d.output.n("replacementCount") + " 处")
                        Act("导出还原钥匙") {
                            d.actionId = result.o("batch").s("batchId")
                            d.sheet = "导出还原钥匙"
                        }
                    }
                    if (f.extension.equals("xlsx", true)) Note("表格公式已在重开时自动重算", Blue)
                    Note("原始明文临时副本将在退出或完成本次处理后自动销毁")
                }
            else
                Stack {
                    val shown =
                        if (expanded) value else value.lineSequence().take(12).joinToString("\n")
                    Text(
                        buildAnnotatedString {
                            append(shown)
                            if (!restore)
                                labels.findAll(shown).forEach {
                                    addStyle(
                                        SpanStyle(color = Seal, fontFamily = FontFamily.Monospace),
                                        it.range.first,
                                        it.range.last + 1,
                                    )
                                }
                        },
                        Modifier.fillMaxWidth().background(Sheet).padding(12.dp),
                        fontSize = 15.sp,
                        lineHeight = 22.sp,
                    )
                    if (value != shown) Act("展开全文") { expanded = true }
                }
        }
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (!d.isFile && !restore)
                Strip {
                    Checkbox(ai, { ai = it })
                    Note("附带 AI 代号保留说明")
                    Act("系统分享") { send() }
                }
            if (restore && !d.isFile) {
                Note("注意输入法云剪贴板风险。退到后台可能延迟清空。", Ochre)
                if (d.seconds != 0)
                    Strip {
                        Note(if (d.seconds < 0) "请检查剪贴板" else "${d.seconds} 秒后清空", Blue)
                        Act("立即清空") { d.expire(true) }
                    }
            }
            if (d.isFile) Act("预览文件", Modifier.fillMaxWidth()) { preview = true }
            Act(
                if (d.isFile) "分享文件" else if (restore) "安全复制原文" else "复制给 AI",
                Modifier.fillMaxWidth(),
                true,
            ) {
                if (d.isFile) send(File(d.output.s("outputPath")))
                else
                    runCatching {
                            d.clip.write(share, restore)
                            d.expire()
                        }
                        .onSuccess { toast(ctx, if (restore) "已复制原文" else "已复制，可直接粘贴给 AI") }
                        .onFailure { toast(ctx, "无法访问系统剪贴板") }
            }
            Act(if (restore) "返回工作台" else if (d.isFile) "再处理一份" else "再脱敏一段", Modifier.fillMaxWidth()) { d.home() }
        }
    }
}

internal val previewTags = Regex(
    """\[(?:(?:公司|机构|人员|地址|地区|标识|敏感词)[A-Z]+(?:英文名|英文简称|简称|曾用名)?[0-9]*(?:异体[0-9]+)?|(?:原文|金额|比率|数值)[0-9]+)\]"""
)

@Composable
private fun FilePreview(path: String, close: () -> Unit) {
    Dialog(
        onDismissRequest = close,
        properties = DialogProperties(
            usePlatformDefaultWidth = false,
            securePolicy = SecureFlagPolicy.SecureOn,
        ),
    ) {
        ProtectDialog(true)
        val offsets = remember(path) { mutableStateListOf(0) }
        val offset = offsets.last()
        key(path, offset) {
            var page by remember { mutableStateOf<Obj?>(null) }
            LaunchedEffect(path, offset) {
                page = withContext(Dispatchers.IO) {
                    try {
                        Core.send("mobile_preview_output", obj("path" to path, "offset" to offset))
                    } catch (_: Failure) {
                        Obj()
                    }
                }
            }
            val next = page?.n("next") ?: 0
            PreviewPage(
                page, offsets.size, next > offset, close,
                previous = {
                    if (offsets.size > 1 && offsets.last() == offset) offsets.removeAt(offsets.lastIndex)
                },
                advance = { if (offsets.last() == offset && next > offset) offsets.add(next) },
            )
        }
    }
}

@Composable
private fun PreviewPage(
    data: Obj?, number: Int, hasNext: Boolean, close: () -> Unit,
    previous: () -> Unit, advance: () -> Unit,
) {
    Column(
        Modifier.fillMaxSize().background(Paper).safeDrawingPadding().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { Title("文件预览 · 只读") }
            Act("完成") { close() }
        }
        Note("仅核对文字与表格内容。查看复杂排版请返回后点「分享文件」。")
        val body = data?.s("text").orEmpty()
        Box(Modifier.weight(1f).fillMaxWidth().background(Sheet).padding(12.dp)) {
            when {
                data == null -> Note("正在读取…")
                !data.has("text") -> Note("无法预览，请返回核对文件", Ochre)
                body.isBlank() -> Note("本页没有可显示的文字")
                else -> Text(
                    remember(body) {
                        buildAnnotatedString {
                            append(body)
                            previewTags.findAll(body).forEach {
                                addStyle(
                                    SpanStyle(color = Seal, fontWeight = FontWeight.Bold),
                                    it.range.first, it.range.last + 1,
                                )
                            }
                        }
                    },
                    Modifier.verticalScroll(rememberScrollState()),
                    fontSize = 16.sp, lineHeight = 25.sp, color = Ink,
                )
            }
        }
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
            Act("上一页", enabled = number > 1) { previous() }
            Note("第 $number 页")
            Act("下一页", enabled = hasNext) { advance() }
        }
    }
}

@Composable
fun Password(d: Desk) {
    var password by remember { mutableStateOf("") }
    val exporting = d.path == null
    Body("请勿将钥匙和脱敏文件发在同一聊天窗口。建议口令与钥匙分开传递。", Ochre)
    Field(password, if (exporting) "请设置临时口令" else "请输入导出时设置的口令", true) { password = it }
    Act(
        if (exporting) "生成并分享" else "确认导入",
        Modifier.fillMaxWidth(),
        true,
        enabled = password.isNotBlank(),
    ) {
        d.unlock(password)
        password = ""
    }
}

@Composable
fun Import(d: Desk) = Stack {
    Title(d.path?.name.orEmpty())
    val p = d.pack
    if (p == null) Password(d)
    else {
        Title(p.s("projectName"))
        Body(
            "词条 " +
                p.n("entityCount") +
                " · 外发 " +
                p.n("batchCount") +
                " 批 · 版本 " +
                p.s("exportedByAppVersion")
        )
        Note("手机端仅用于还原，不修改电脑项目", Ochre)
        if (p.b("alreadyImported")) Body("已导入过同一项目，继续将覆盖本机副本。", Danger)
        Act(if (p.b("alreadyImported")) "确认覆盖" else "导入供还原", Modifier.fillMaxWidth(), true) {
            d.unlock("")
        }
    }
}

@Composable
fun Records(d: Desk, pick: (String) -> Unit) {
    val project = d.projectTab
    val list =
        (if (project) d.packs else d.batches).sortedByDescending {
            it.s(if (project) "projectId" else "batchId") == d.highlight
        }
    Column(
        Modifier.fillMaxSize().padding(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row {
                Act("极速记录", Modifier.weight(1f), on = !project) { d.projectTab = false }
                Act("导入的项目", Modifier.weight(1f), on = project) { d.projectTab = true }
            }
            if (project) Note("仅用于还原电脑外发的改稿，不修改电脑项目")
            Strip {
                Act(if (project) "导入项目包" else "导入钥匙") { pick("key") }
                if (!project && list.isNotEmpty()) Act("全部清空", danger = true) { d.sheet = "全部清空" }
            }
            if (list.isEmpty()) {
                Title(if (project) "还没有导入电脑项目包" else "还没有最近处理记录")
                Note(if (project) "可导入电脑项目包，只读还原改稿。" else "脱敏后默认加密保存 7 天，方便还原改稿。")
                Act("返回工作台") { d.page = Page.Home }
            }
        }
        LazyColumn(Modifier.fillMaxWidth(), contentPadding = PaddingValues(horizontal = 16.dp)) {
            items(list) { r ->
                val id = r.s(if (project) "projectId" else "batchId")
                var open by remember(id) { mutableStateOf(id == d.highlight) }
                Column(
                    Modifier.fillMaxWidth()
                        .background(if (id == d.highlight) Wash else Sheet)
                        .clickable { open = !open }
                        .padding(12.dp)
                ) {
                    Title(r.title())
                    if (project)
                        Note(
                            r.date("importedAt") +
                                " · " +
                                r.n("entityCount") +
                                " 词 · " +
                                r.n("batchCount") +
                                " 批 · " +
                                r.s("exportedByAppVersion")
                        )
                    else {
                        val days =
                            (r.optLong("expiresAt", 0) - System.currentTimeMillis() / 1000) / 86400
                        val expiry =
                            when {
                                r.b("memoryOnly") -> "关闭即毁"
                                r.isNull("expiresAt") -> "手动删除"
                                days < 1 -> "今天到期"
                                else -> "剩 $days 天"
                            }
                        Note(
                            r.date("createdAt") +
                                " · " +
                                if (r.s("inputKind") == "Text") "文字" else "单文件"
                        )
                        Note("金额" + modes[r.s("amountMode")] + " · " + expiry)
                    }
                    if (open)
                        Strip {
                            Act("现在去还原") {
                                d.selected = r.target()
                                d.page = Page.Home
                            }
                            if (!project)
                                Act("导出还原钥匙") {
                                    d.actionId = id
                                    d.sheet = "导出还原钥匙"
                                }
                            Act(if (project) "移除副本" else "立即销毁", danger = true) {
                                d.actionId = id
                                d.sheet = if (project) "移除副本" else "立即销毁"
                            }
                        }
                }
                HorizontalDivider(color = Rule)
            }
        }
    }
}
