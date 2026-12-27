package org.veildraft.android

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*

fun plannedCount(total: Int, anchors: Int, excluded: Int, enabled: Boolean): Int =
    if (enabled) maxOf(anchors, total - excluded) else anchors

val groups = listOf("复查新发现", "公司与机构", "人员", "编号与联系方式", "地址与其他", "公共机构", "地区名", "低置信")
val kinds =
    mapOf(
        "Company" to "公司",
        "Organization" to "机构",
        "Person" to "人员",
        "Identifier" to "编号",
        "Address" to "地址",
        "Region" to "地区",
        "Sensitive" to "敏感词",
    )
val modes = mapOf("Pass" to "保留", "Mask" to "遮罩", "Scale" to "随机等比缩放")
val numbers = mapOf("amount" to "金额", "ratio" to "比率", "quantity" to "其他定量数据")

data class Term(
    val word: String,
    val tag: String,
    val entity: String,
    val kind: String,
    val group: Int,
    val hits: Int,
    val mandatory: Boolean,
    val on: Boolean,
    val pending: Boolean,
    val reason: String,
    val full: String,
)

fun Desk.rows(): List<Term> {
    val hints = mask.list("lowConfidenceCandidates").associateBy { it.s("original") }
    val normal = mask.list("candidates").associateBy { it.s("original") }
    val result = mutableMapOf<String, Term>()
    for (e in plan.list("entities")) for (t in e.list("terms")) {
        val word = t.s("original")
        val count = t.optInt("occurrenceCount", t.list("samples").size)
        if (count == 0) continue
        val kind = e.s("kind")
        val group =
            when {
                t.list("samples").any { it.s("source") == "review" } -> 0
                kind == "Region" || normal[word]?.b("isRegion") == true -> 6
                normal[word]?.b("isPublicInstitution") == true -> 5
                word in hints -> 7
                kind == "Company" || kind == "Organization" -> 1
                kind == "Person" -> 2
                kind == "Identifier" -> 3
                else -> 4
            }
        result[word] =
            Term(
                word,
                t.s("previewTag"),
                e.s("entityId"),
                kind,
                group,
                count,
                t.b("mandatory"),
                t.b("mandatory") || t.b("selected"),
                !t.b("confirmed") &&
                    t.s("form") == "Short" &&
                    word.codePointCount(0, word.length) <= 2 &&
                    word !in kept,
                hints[word]?.s("reason").orEmpty(),
                e.s("full"),
            )
    }
    for ((word, h) in hints) result.putIfAbsent(
        word,
        Term(
            word,
            h.s("previewTag"),
            "",
            h.s("suggestedKind"),
            7,
            h.n("occurrenceCount"),
            false,
            false,
            false,
            h.s("reason"),
            word,
        ),
    )
    return result.values.toList()
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Review(d: Desk) {
    val terms = remember(d.plan, d.kept) { d.rows() }
    val pending = terms.filter { it.pending }
    var query by remember { mutableStateOf("") }
    var closed by remember { mutableStateOf(setOf(6, 7)) }
    var linking by remember { mutableStateOf(emptyList<Term>()) }
    val list = rememberLazyListState()
    LaunchedEffect(d.reviewTask) {
        if (d.reviewTask.isNotEmpty()) {
            query = ""
            closed = closed - 0
            list.scrollToItem(0)
        }
    }
    fun toggle(rows: List<Term>, on: Boolean, checked: Boolean = false) {
        if (d.updating) return
        val regions = rows.filter { it.group == 6 }
        if (on && regions.isNotEmpty() && !checked) {
            val conflicts =
                terms.filter {
                    it.group == 5 &&
                        !it.on &&
                        regions.any { region -> it.word.contains(region.word) }
                }
            if (conflicts.isNotEmpty()) {
                linking = rows + conflicts
                return
            }
        }
        val edits =
            rows
                .filter { !it.mandatory && (it.on != on || it.pending) }
                .map { obj("action" to "toggle", "original" to it.word, "selected" to on) }
        if (edits.isNotEmpty()) d.edit(*edits.toTypedArray())
    }
    if (linking.isNotEmpty())
        AlertDialog(
            onDismissRequest = { linking = emptyList() },
            shape = shape,
            title = {
                ProtectDialog(d.secure)
                Title("同时替换含地名的公共机构？")
            },
            text = { Body(linking.joinToString("、") { it.word } + "。不一起替换会被残留检查拦下。") },
            confirmButton = {
                Act("一起替换") {
                    toggle(linking, true, true)
                    linking = emptyList()
                }
            },
            dismissButton = { Act("取消") { linking = emptyList() } },
        )
    val n = d.mask.o("numericSummary")
    val count =
        remember(n, d.options) {
            val f = d.file ?: Obj()
            val tables = f.list("excelSheets") + f.list("wordTables") + f.o("csvInfo")
            val dropped =
                tables
                    .flatMap { it.list("candidateAmountColumns") }
                    .filterNot { it.b("defaultSelected") }
            numbers.keys.sumOf { key ->
                val total = n.n(key + "Count")
                val anchors = if (key == "amount") minOf(total, n.n("publicAnchorCount")) else 0
                val excluded =
                    dropped
                        .filter { it.s("numericKind").ifEmpty { "Amount" }.lowercase() == key }
                        .sumOf { it.n("sampleCount") - it.n("publicAnchorCount") }
                plannedCount(total, anchors, excluded, d.options[key] != "Pass")
            }
        }
    val selected = terms.filter { it.on }.sumOf { it.hits }
    val filtered =
        terms
            .filter { it.word.contains(query, true) || it.tag.contains(query, true) }
            .groupBy { if (it.pending) -1 else it.group }
            .toSortedMap()
    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        val inset = Modifier.padding(horizontal = 16.dp)
        Column(inset, verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Title("将替换 $selected 处敏感词" + if (count > 0) " · $count 处数据" else "", size = 17)
            Field(query, "搜索原文或代号") { query = it }
            if (d.notice.isNotEmpty())
                Strip {
                    Note(d.notice, Ochre)
                    if (d.scan.b("modelSkippedDueToLength")) Act("改用模型重扫") { d.rescan(true, true) }
                    Act("知道了") { d.notice = "" }
                }
        }
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(horizontal = 16.dp),
            state = list,
        ) {
            if (filtered.isEmpty())
                item {
                    if (query.isEmpty()) Note("未发现需要替换的敏感词")
                    else
                        Column {
                            Note("没有找到匹配的词条")
                            Act("清空搜索") { query = "" }
                        }
                }
            for ((g, rows) in filtered) {
                val open = g !in closed || query.isNotEmpty()
                stickyHeader {
                    Column(Modifier.background(Paper)) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Column(Modifier.weight(1f)) {
                                Title((if (g < 0) "待确认简称" else groups[g]) + "（${rows.size}）")
                                if (g >= 5) Note("默认保留")
                            }
                            if (g < 0) {
                                Act("全替换") { toggle(rows, true) }
                                Act("全保留") { toggle(rows, false) }
                            } else {
                                val all = rows.all { it.on }
                                Act(if (all) "取消全选" else "全选") { toggle(rows, !all) }
                                Act(if (open) "收起" else "展开") {
                                    closed = if (open) closed + g else closed - g
                                }
                            }
                        }
                        Line()
                    }
                }
                if (open)
                    items(rows, key = { it.word }) { r ->
                        Row(
                            Modifier.fillMaxWidth().background(if (r.pending) Pending else Sheet)
                                .padding(horizontal = 6.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Column(
                                Modifier.weight(1f).clickable { d.context(r) }
                                    .heightIn(min = 48.dp).padding(4.dp)
                            ) {
                                Text(
                                    r.word,
                                    color = if (r.on || r.pending) Ink else Mute,
                                    fontWeight = FontWeight.SemiBold,
                                )
                                val detail = if (r.pending) "两字简称，请确认" else if (r.on) r.tag else "保留原文"
                                Note("$detail · ${r.hits} 处", if (r.pending) Ochre else if (r.on) Seal else Mute)
                                if (r.reason.isNotBlank()) Note(r.reason)
                            }
                            if (r.pending) {
                                Act("替换") { toggle(listOf(r), true) }
                                Act("保留") { toggle(listOf(r), false) }
                            } else {
                                if (r.mandatory) Note("必替", Danger)
                                Act(
                                    if (r.on) "替换" else "保留",
                                    on = r.on,
                                    enabled = !r.mandatory,
                                    reviewChoice = true,
                                ) {
                                    toggle(listOf(r), !r.on)
                                }
                            }
                        }
                        HorizontalDivider(color = Rule)
                    }
            }
            if (numbers.keys.any { n.n(it + "Count") > 0 }) {
                item {
                    Row(Modifier.fillMaxWidth().padding(vertical = 10.dp)) {
                        Title("数值", size = 17)
                        Spacer(Modifier.weight(1f))
                        Note("点开逐类设置")
                    }
                    Line()
                }
                numbers.forEach { (k, t) ->
                    item {
                        Row(
                            Modifier.fillMaxWidth().background(Sheet)
                                .clickable(role = androidx.compose.ui.semantics.Role.Button) {
                                    if (!d.updating) d.sheet = "数值处理"
                                }.heightIn(min = 52.dp).padding(horizontal = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Body(t)
                            Note("${n.n(k + "Count")} 处")
                            Spacer(Modifier.weight(1f))
                            Note("${modes[d.options[k]]}  ›", if (d.options[k] == "Pass") Mute else Seal)
                        }
                        HorizontalDivider(color = Rule)
                    }
                }
            }
        }
        Line()
        if (d.isFile && (d.risks.isNotEmpty() || d.blocked))
            Act("文档风险", inset.fillMaxWidth()) { if (!d.updating) d.sheet = "文档风险" }
        Act(
            when {
                pending.isNotEmpty() -> "还有 ${pending.size} 个简称待确认"
                d.blocked -> "请先处理文档风险"
                d.isFile -> "一键导出"
                else -> "一键脱敏"
            },
            inset.fillMaxWidth(),
            true,
            enabled = !d.blocked && pending.isEmpty(),
        ) {
            d.export()
        }
    }
}

@Composable
fun Highlight(sample: Obj, after: Boolean) {
    val s = sample.s(if (after) "afterSnippet" else "beforeSnippet")
    val a = sample.n(if (after) "afterHighlightStart" else "highlightStart")
    val b = sample.n(if (after) "afterHighlightEnd" else "highlightEnd")
    Text(
        buildAnnotatedString {
            append(s)
            if (a in 0 until b && b <= s.length)
                addStyle(
                    if (after) SpanStyle(color = Seal, textDecoration = TextDecoration.Underline)
                    else SpanStyle(background = Pending),
                    a,
                    b,
                )
        },
        fontSize = 15.sp,
        color = Ink,
    )
}

internal data class ReleaseKey(val key: String, val tag: String, val restricted: Boolean)

internal fun residueKeys(rows: List<ReleaseKey>): Set<String> {
    // A single release applies to all occurrences of its tag.
    val blocked = rows.filter { it.restricted || it.key.isBlank() }.flatMap { listOf(it.tag, it.key) }.toSet()
    return rows.map { it.key }.toSet() - blocked
}

internal fun highlightedResidue(snippet: String, word: String) = buildAnnotatedString {
    append(snippet)
    if (word.isEmpty()) return@buildAnnotatedString
    var start = snippet.indexOf(word)
    while (start >= 0) {
        val end = start + word.length
        addStyle(SpanStyle(color = Seal, background = Pending, fontWeight = FontWeight.Bold), start, end)
        start = snippet.indexOf(word, end)
    }
}

@Composable
fun ResiduePanel(hits: List<Obj>, close: () -> Unit, retry: (Set<String>) -> Unit) {
    val keys = remember(hits) {
        residueKeys(hits.map { hit ->
            ReleaseKey(
                hit.s("allowKey"), hit.s("matchedTag"),
                hit.b("regionConflict") || hit.b("fromBlocklist") || hit.b("isAmount"),
            )
        })
    }
    var allow by remember(hits) { mutableStateOf(emptySet<String>()) }
    Column(
        Modifier.fillMaxWidth().fillMaxHeight(0.88f).padding(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { Title("还有原文未替换", Ink, 20) }
            Act("关闭", click = close)
        }
        Line()
        LazyColumn(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            item {
                Body("你选了替换，但下面的词组里还留着原文。点「关闭」返回核对页，用「补词」添加完整名称后再导出。")
            }
            if (keys.isNotEmpty()) {
                item {
                    Note("请确认可公开。同一代号会在所有位置放行。")
                    val all = allow == keys
                    Act("全部确认公开", Modifier.fillMaxWidth(), on = all) {
                        allow = if (all) emptySet() else keys
                    }
                }
            }
            items(hits) { hit ->
                val word = hit.s("original")
                val key = hit.s("allowKey")
                Column(
                    Modifier.fillMaxWidth().background(Sheet).border(1.dp, Rule).padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.weight(1f)) { Title(word) }
                        Note(hit.s("partLabel").ifBlank { "文档内容" })
                    }
                    Text(highlightedResidue(hit.s("snippet"), word), color = Ink, fontSize = 15.sp)
                    if (key in keys) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.weight(1f)) { Note(key) }
                            Act("确认公开", on = key in allow) {
                                allow = if (key in allow) allow - key else allow + key
                            }
                        }
                    } else {
                        Note(if (hit.b("regionConflict")) "不能放行，请同时替换公共机构或保留地区名。" else "不能放行，请返回核对。", Danger)
                    }
                }
            }
        }
        Line()
        Act("放行并重试", Modifier.fillMaxWidth(), primary = true, enabled = allow.isNotEmpty()) {
            retry(allow.intersect(keys))
        }
    }
}

@Composable
fun ReviewPanel(d: Desk) {
    val row = d.focus
    when (d.sheet) {
        "上下文" ->
            if (row != null) {
                Title(row.word + "  " + row.tag)
                Note("共 ${d.occurrences} 处，已显示 ${d.samples.size} 处")
                d.samples.forEachIndexed { i, s ->
                    Column(
                        Modifier.fillMaxWidth()
                            .background(Sheet)
                            .border(1.dp, if (i == 0) Seal else Rule)
                            .padding(12.dp)
                    ) {
                        Note(s.s("location"))
                        Highlight(s, false)
                        Highlight(s, true)
                    }
                }
                if (d.samples.size < d.occurrences) Act("加载更多") { d.context(row, true) }
                Strip {
                    if (row.entity.isNotEmpty()) {
                        Act("改词") { d.sheet = "改词" }
                        Act("归并") { d.sheet = "归并" }
                    }
                    Act("总是放行") { d.rule(row.word, "Allow") }
                    Act("总是替换") { d.rule(row.word, "Block") }
                }
            }
        "归并" -> {
            var form by remember { mutableStateOf("Short") }
            Strip {
                mapOf("Short" to "简称", "English" to "英文名", "Former" to "曾用名").forEach { (f, t) ->
                    Act(t, on = form == f) { form = f }
                }
            }
            Note("选择要归入的词条")
            d.plan
                .list("entities")
                .filter { it.s("entityId") != row?.entity }
                .forEach {
                    Act(it.s("full")) {
                        d.edit(
                            obj(
                                "action" to "merge_entities",
                                "sourceEntityId" to row?.entity,
                                "targetEntityId" to it.s("entityId"),
                                "targetForm" to form,
                            )
                        )
                    }
                }
        }
        "补词",
        "改词" -> {
            var term by remember { mutableStateOf(row?.full.orEmpty()) }
            var kind by remember { mutableStateOf(row?.kind ?: "Company") }
            Field(term, "请输入原文") { term = it }
            Note("多截或少截字时，请直接修改上面的词")
            Strip { kinds.forEach { (k, t) -> Act(t, on = k == kind) { kind = k } } }
            Act("确认", enabled = term.isNotBlank()) {
                d.edit(
                    obj(
                        "action" to if (row == null) "add_term" else "rename_full",
                        "entityId" to row?.entity,
                        "original" to term,
                        "kind" to kind,
                    )
                )
            }
        }
        "文档风险" -> {
            d.file?.optJSONObject("blockingError")?.let { Body(it.s("title"), Danger) }
            val names =
                mapOf(
                    "ImagesPresent" to "图片默认移除，保留前请检查敏感内容",
                    "WordRevisionsAndComments" to "修订与批注联动脱敏",
                    "PptEmbeddedWorkbooks" to "内嵌工作簿联动脱敏",
                    "WordEmbeddedWorkbooks" to "内嵌工作簿联动脱敏",
                    "EmbeddedOle" to "剥离仅影响导出件，还原时无法找回附件",
                    "ExcelFormulaCacheS1" to "公式重开时自动重算",
                    "ExistingTokenCollision" to "原文已有代号，请仔细核对",
                    "PublicAnchorForcedMask" to "公开基准强制遮罩",
                )
            for (r in d.risks) {
                Body(names[r] ?: "文档内的隐藏内容或缓存将自动处理")
                if (r == "EmbeddedOle") {
                    Act("剥离附件", on = d.policy["olePolicy"] != null) {
                        d.policy = if ("olePolicy" in d.policy) d.policy - "olePolicy"
                            else d.policy + ("olePolicy" to "StripEmbeddedOle")
                        d.changed = true
                    }
                }
                if (r == "ImagesPresent")
                    Strip {
                        for ((v, t) in
                            mapOf(
                                "RemoveAllImages" to "移除图片",
                                "KeepImagesConfirmed" to "保留图片",
                            )) Act(t, on = d.policy["imagePolicy"] == v) {
                            d.policy = d.policy + ("imagePolicy" to v)
                            d.changed = true
                        }
                    }
            }
            Act("排除此文件") { d.home() }
        }
        "数值处理" -> {
            val n = d.mask.o("numericSummary")
            for ((k, t) in numbers) {
                val table = n.n("table" + k.replaceFirstChar { it.uppercase() } + "Count")
                Title(t + " · 正文 " + (n.n(k + "Count") - table) + " 处 · 表格 $table 处")
                if (k == "amount") Note("公开基准强制遮罩 " + n.n("publicAnchorCount") + " 处")
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for ((m, label) in modes) if (m != "Scale" || k == "amount")
                        Act(
                            label,
                            Modifier.weight(if (m == "Scale") 1.8f else 1f)
                                .border(1.dp, if (d.options[k] == m) Seal else Mute, shape),
                            primary = d.options[k] == m,
                            on = d.options[k] == m,
                        ) {
                            if (m == "Scale" && !d.settings.b("scaleWarningAcknowledged"))
                                d.sheet = "缩放风险"
                            else {
                                d.options = d.options + (k to m)
                                d.changed = true
                            }
                        }
                }
            }
            Note("表格数值列已按默认推荐处理，逐列微调请使用电脑版")
        }
        "缩放风险" -> {
            Title("确认使用随机等比缩放？")
            Body("软件会为本批金额乘以随机倍数，保留相对比例但存在通过已知公开数值反推的风险。涉及注册资本、面值等公开基准将自动强制遮罩。")
            Act("确认使用") {
                d.pref("scaleWarningAcknowledged", true) {
                    d.options = d.options + ("amount" to "Scale")
                    d.changed = true
                    d.sheet = "数值处理"
                }
            }
            Act("改用遮罩") {
                d.options = d.options + ("amount" to "Mask")
                d.sheet = "数值处理"
            }
        }
        "放弃核对" -> {
            Title("放弃本次核对？")
            Act("放弃", danger = true) { d.home() }
        }
    }
}
