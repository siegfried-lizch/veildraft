package org.veildraft.android

import android.content.Intent
import android.os.Bundle
import android.view.WindowManager.LayoutParams.FLAG_SECURE
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.*
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts.OpenDocument
import androidx.activity.viewModels
import androidx.compose.foundation.*
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import java.io.File

class MainActivity : ComponentActivity() {
    private val desk by viewModels<Desk>()
    private var covered by mutableStateOf(true)
    private var protectedWindow by mutableStateOf(false)
    private val pick =
        registerForActivityResult(OpenDocument()) { uri ->
            if (uri != null) desk.open(listOf(uri), desk.pickerMode)
        }

    private fun accept(i: Intent) {
        if (i.action == null || i.action == Intent.ACTION_MAIN) return
        try {
            if (desk.busy.isNotEmpty() || desk.page != Page.Home || desk.text.isNotEmpty())
                fail("请先结束当前处理，再打开文件")
            val links = incoming(i)
            if (links.isNotEmpty()) desk.open(links)
            else if (i.action == Intent.ACTION_SEND && i.type == "text/plain")
                desk.text = i.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
            else fail("暂不支持这种文件格式")
        } catch (e: Exception) {
            desk.error = (e as? Failure)?.error ?: obj("title" to "无法打开文件")
        }
    }

    private fun applyPrivacy(enabled: Boolean) {
        // Some builds discard the requested bit in Window.setFlags. Publish the
        // full layout parameters and verify the result before rendering any draft.
        protectedWindow = window.protect(enabled)
        if (android.os.Build.VERSION.SDK_INT >= 33) setRecentsScreenshotEnabled(!enabled)
    }

    // Report only the application-side request. A device compositor must be checked separately.
    override fun dump(
        prefix: String,
        fd: java.io.FileDescriptor?,
        writer: java.io.PrintWriter,
        args: Array<out String>?,
    ) {
        writer.println(
            prefix +
                "secureWindowRequested=" +
                desk.secure +
                " secureWindowFlag=" +
                (window.attributes.flags and FLAG_SECURE != 0)
        )
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        applyPrivacy(true)
        enableEdgeToEdge()
        if (!desk.ready && desk.busy.isEmpty())
            desk.start { if (savedInstanceState == null) accept(intent) }
        setContent {
            val secure = desk.secure
            LaunchedEffect(secure) { applyPrivacy(secure) }
            MaterialTheme(
                colorScheme =
                    lightColorScheme(
                        primary = Seal,
                        background = Paper,
                        surface = Sheet,
                        onSurface = Ink,
                        onBackground = Ink,
                    )
            ) {
                if (covered)
                    Box(Modifier.fillMaxSize().background(Paper), Alignment.Center) {
                        Title("素   已保护当前底稿", Seal)
                    }
                else if (secure && !protectedWindow) {
                    Column(
                        Modifier.fillMaxSize()
                            .background(Paper)
                            .safeDrawingPadding()
                            .padding(16.dp)
                            .verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Title("本机未启用防截屏保护", Danger, 20)
                        Body("已遮住底稿。请重试，或改用其他设备。手动关闭保护后，屏幕内容可能被截屏或录制。")
                        Act("重试") { applyPrivacy(true) }
                        var confirming by remember { mutableStateOf(false) }
                        if (!confirming) Act("关闭防截屏") { confirming = true }
                        else {
                            Body("确认在没有防截屏保护的情况下继续？", Danger)
                            Act("仍要关闭", danger = true) { desk.secure = false }
                            Act("保持开启") { confirming = false }
                        }
                    }
                } else
                    App(desk) { mode ->
                        desk.pickerMode = mode
                        runCatching {
                                pick.launch(
                                    if (mode == "doc")
                                        arrayOf(
                                            "text/plain",
                                            "text/markdown",
                                            "text/csv",
                                            "application/octet-stream",
                                            "application/vnd.ms-excel",
                                            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                                            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                                            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
                                        )
                                    else arrayOf("*/*")
                                )
                            }
                            .onFailure { desk.error = obj("title" to "本机暂时无法选择文件") }
                    }
            }
        }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        applyPrivacy(desk.secure)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        accept(intent)
    }

    override fun onResume() {
        super.onResume()
        applyPrivacy(desk.secure)
        covered = false
        desk.expire()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            applyPrivacy(desk.secure)
            desk.expire()
        }
    }

    override fun onPause() {
        covered = true
        super.onPause()
    }

    override fun onStop() {
        desk.release("Background")
        super.onStop()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        desk.release("MemoryWarning")
    }
}

private fun android.view.Window.protect(enabled: Boolean): Boolean {
    val layout = attributes
    layout.flags = if (enabled) layout.flags or FLAG_SECURE else layout.flags and FLAG_SECURE.inv()
    attributes = layout
    return attributes.flags and FLAG_SECURE != 0
}

// Compose dialogs and modal sheets have their own windows.
@Composable
fun ProtectDialog(enabled: Boolean) {
    val parent =
        LocalView.current.parent as? androidx.compose.ui.window.DialogWindowProvider ?: return
    SideEffect {
        val w = parent.window
        if (enabled && w.attributes.flags and FLAG_SECURE == 0) w.protect(true)
    }
}

val Paper = Color(0xFFF6F2EA)
val Sheet = Color(0xFFFFFDF8)
val Ink = Color(0xFF1D1B18)
val Soft = Color(0xFF433E37)
val Mute = Color(0xFF736B60)
val Rule = Color(0xFFDDD3C3)
val Strong = Color(0xFFC8BDAB)
val Seal = Color(0xFFB3261E)
val Wash = Color(0xFFF8EFE4)
val Ochre = Color(0xFF8A6414)
val Pending = Color(0xFFFBF3DD)
val Pine = Color(0xFF3F5A28)
val Danger = Color(0xFF721F30)
val Blue = Color(0xFF2F4A6D)
val shape = RoundedCornerShape(3.dp)

@Composable
fun Title(text: String, color: Color = Ink, size: Int = 15) =
    Text(
        text,
        color = color,
        fontFamily = FontFamily.Serif,
        fontWeight = FontWeight.Bold,
        fontSize = (size * minOf(1f, 1.35f / LocalDensity.current.fontScale)).sp,
        lineHeight = (size * 1.3).sp,
        letterSpacing = 0.04.em,
    )

@Composable
fun Note(text: String, color: Color = Mute) =
    Text(text, color = color, fontSize = 13.sp, lineHeight = 18.sp)

@Composable
fun Body(text: String, color: Color = Ink) =
    Text(text, color = color, fontSize = 15.sp, lineHeight = 22.sp)

@Composable fun Line() = HorizontalDivider(thickness = 1.5.dp, color = Ink)

@Composable
fun Act(
    label: String,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    on: Boolean? = null,
    enabled: Boolean = true,
    danger: Boolean = false,
    reviewChoice: Boolean = false,
    click: () -> Unit,
) {
    val events = remember { MutableInteractionSource() }
    val pressed by events.collectIsPressedAsState()
    val color =
        when {
            !enabled -> Rule
            danger && pressed -> Color(0xFF511222)
            danger -> Danger
            primary && pressed -> Color(0xFF921F19)
            primary -> Seal
            reviewChoice && pressed -> if (on == true) Color(0xFFE8C4B3) else Wash
            reviewChoice -> if (on == true) Wash else Sheet
            on == true && pressed -> Soft
            on == true -> Ink
            pressed -> Wash
            else -> Sheet
        }
    Box(
        modifier
            .defaultMinSize(48.dp, 48.dp)
            .clip(shape)
            .background(color)
            .border(
                1.dp,
                when {
                    reviewChoice -> if (on == true) Color(0xFFE8C4B3) else Strong
                    primary || on == true || danger -> color
                    else -> Strong
                },
                shape,
            )
            .semantics {
                if (on != null) {
                    selected = on
                    stateDescription = when {
                        reviewChoice -> if (on) "当前替换" else "当前保留"
                        on -> "已选中"
                        else -> "未选中"
                    }
                }
            }
            .clickable(
                interactionSource = events,
                indication = null,
                enabled = enabled,
                role = androidx.compose.ui.semantics.Role.Button,
                onClick = click,
            )
            .padding(horizontal = 9.dp, vertical = 6.dp),
        Alignment.Center,
    ) {
        Text(
            label,
            color = when {
                !enabled -> Soft
                reviewChoice -> if (on == true) Seal else Ink
                primary || danger || on == true -> Sheet
                else -> Ink
            },
            fontSize =
                ((if (primary) 15 else 13) * minOf(1f, 1.35f / LocalDensity.current.fontScale)).sp,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
fun Strip(content: @Composable RowScope.() -> Unit) =
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )

@Composable
fun Stack(content: @Composable ColumnScope.() -> Unit) =
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp, 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        content = content,
    )

@Composable
fun Field(value: String, hint: String, secret: Boolean = false, change: (String) -> Unit) {
    OutlinedTextField(
        value,
        change,
        Modifier.fillMaxWidth(),
        placeholder = { Body(hint, Mute) },
        shape = RoundedCornerShape(2.dp),
        singleLine = true,
        visualTransformation =
            if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions =
            if (secret)
                androidx.compose.foundation.text.KeyboardOptions(
                    keyboardType = androidx.compose.ui.text.input.KeyboardType.Password
                )
            else androidx.compose.foundation.text.KeyboardOptions.Default,
    )
}

fun toast(c: android.content.Context, text: String) =
    Toast.makeText(c, text, Toast.LENGTH_SHORT).show()

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun App(d: Desk, pick: (String) -> Unit) {
    val ctx = LocalContext.current
    val tabs = d.page in listOf(Page.Home, Page.Settings, Page.Records)
    fun back() {
        if (d.changed && d.page == Page.Review) d.sheet = "放弃核对"
        else if (tabs) d.page = Page.Home else d.home()
    }
    BackHandler(d.page != Page.Home || d.busy.isNotEmpty()) {
        if (d.busy.isEmpty()) back() else if (d.canCancel) d.cancel()
    }
    val ime = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    Column(Modifier.fillMaxSize().background(Paper).safeDrawingPadding().imePadding()) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (!tabs) Act("返回") { if (d.busy.isEmpty()) back() }
            else
                Box(Modifier.size(30.dp).background(Seal), Alignment.Center) {
                    Title("素", Sheet, 17)
                }
            Box(Modifier.weight(1f)) {
                Title(
                    when (d.page) {
                        Page.Home -> "素 稿"
                        Page.Settings -> "设置"
                        Page.Records -> "记录"
                        Page.Review -> "脱敏核对"
                        Page.Restore -> "还原核对"
                        Page.Done -> "处理结果"
                        Page.Import -> "导入"
                        else -> "接收文档"
                    },
                    size = 17,
                )
            }
            if (d.page == Page.Restore) Act("换记录") { d.history(true) }
            else if (d.page == Page.Review)
                Act("补词") {
                    if (d.updating) return@Act
                    d.focus = null
                    d.sheet = "补词"
                }
            else if (tabs)
                Act(
                    "● " +
                        if (!d.ready) "加载中…"
                        else if (d.settings.s("recognitionMode") == "localLite") "均衡识别" else "纯规则"
                ) {
                    d.sheet = "识别说明"
                }
        }
        Line()
        Box(Modifier.weight(1f).padding(horizontal = if (d.page == Page.Home) 16.dp else 0.dp)) {
            key(d.page) {
                when (d.page) {
                    Page.Home -> Home(d, pick, ime)
                    Page.Pick ->
                        Stack {
                            Title("手机端每次处理 1 份文件，请选择要处理的那一份")
                            d.uris.forEach { (uri, name) -> Act(name) { d.open(listOf(uri)) } }
                        }
                    Page.Match -> Matches(d, pick)
                    Page.Review -> Review(d)
                    Page.Restore -> Restore(d)
                    Page.Done -> Done(d)
                    Page.Import -> Import(d)
                    Page.Records -> Records(d, pick)
                    Page.Settings -> Settings(d)
                }
            }
        }
        if (tabs && !ime) {
            Line()
            Row(
                Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                listOf(Page.Home to "工作台", Page.Records to "记录", Page.Settings to "设置").forEach {
                    (p, t) ->
                    Act(t, Modifier.weight(1f), on = d.page == p) {
                        if (p == Page.Records) d.history() else d.page = p
                    }
                }
            }
        }
    }
    if (d.sheet.isNotEmpty())
        key(d.sheet) {
            ModalBottomSheet(
                onDismissRequest = { d.sheet = "" },
                containerColor = Paper,
                shape = shape,
                sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            ) {
                ProtectDialog(d.secure)
                if (d.sheet == "残留拦截核对") {
                    DisposableEffect(d) {
                        onDispose { if (d.sheet != "残留拦截核对") d.hits = emptyList() }
                    }
                    ResiduePanel(d.hits, { d.sheet = "" }, d::export)
                } else {
                    Column(
                        Modifier.fillMaxWidth()
                            .heightIn(max = (LocalConfiguration.current.screenHeightDp * 0.85).dp)
                            .verticalScroll(rememberScrollState())
                            .padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Title(d.sheet, Ink, 20)
                        Line()
                        Panel(d)
                        Act("关闭", Modifier.fillMaxWidth()) { d.sheet = "" }
                    }
                }
            }
        }
    if (d.busy.isNotEmpty() && !d.updating)
        AlertDialog(
            onDismissRequest = {},
            shape = shape,
            containerColor = Sheet,
            title = {
                ProtectDialog(d.secure)
                Title(d.progress.s("label").ifEmpty { d.busy })
            },
            text = {
                Column {
                    val total = d.progress.n("total")
                    if (total > 0) {
                        LinearProgressIndicator(
                            progress = { d.progress.n("current").toFloat() / total }
                        )
                        Note("已完成 " + d.progress.n("current") + " / " + total)
                    } else LinearProgressIndicator()
                    if (d.isFile) Note(File(d.source.strings("paths").firstOrNull().orEmpty()).name)
                    if (d.busy == "正在离线解密校验…") Note("为保护对照表安全，解密通常需要 1–3 秒。")
                }
            },
            confirmButton = { if (d.canCancel) Act("取消") { d.cancel() } },
        )
    d.error?.let { e ->
        val action =
            if (!d.ready) "重试"
            else if ((route(e) == "重试" && !d.canRetry) || e.s("code") == "ERR_EMBEDDED_OLE_BLOCKED")
                "知道了"
            else route(e)
        AlertDialog(
            onDismissRequest = {},
            shape = shape,
            containerColor = Sheet,
            title = {
                ProtectDialog(d.secure)
                Title(e.s("title"), Danger)
            },
            text = {
                Column {
                    if (e.s("message") != e.s("title")) Body(e.s("message"))
                    val count = e.o("detail").n("candidateCount")
                    if (count > 0) Note("复查发现 $count 处，请重新识别并核对。", Ochre)
                }
            },
            confirmButton = {
                Act(action) {
                    d.error = null
                    when (action) {
                        "重试" -> if (!d.ready) d.start {} else d.again()
                        "返回首页" -> d.home()
                        "重新识别" -> if (d.source.has("kind")) d.rescan() else d.home()
                        IMPORT_ACTION -> pick("key")
                        "改用纯规则" ->
                            d.pref("recognitionMode", "ruleOnly") {
                                if (d.source.has("kind")) d.rescan()
                            }
                        "去处理" -> if (d.page == Page.Review) d.sheet = "文档风险" else d.home()
                        "去核对" ->
                            if (e.s("code") == "ERR_REVIEW_CANDIDATES") d.rescan(true)
                            else d.sheet = ""
                    }
                }
            },
        )
    }
    LaunchedEffect(d.shareKey) {
        d.shareKey?.let {
            runCatching { ctx.share(it) }.onFailure { toast(ctx, "无法分享文件") }
            d.shareKey = null
        }
    }
}

val labels =
    Regex(
        """[\[［【〔]\s*(?:(?:公司|机构|人员|标识|地址|地区|敏感词)[A-Z]{1,3}[^\]］】〕\n]{0,8}|金额\d{1,5})\s*[\]］】〕]"""
    )

@Composable
fun Home(d: Desk, pick: (String) -> Unit, ime: Boolean) {
    val ctx = LocalContext.current
    var focused by remember { mutableStateOf(false) }
    val auto = remember(d.text) { labels.containsMatchIn(d.text) } || d.selected != null
    Column(
        Modifier.fillMaxSize().padding(vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        d.selected?.let {
            Strip {
                Note(it.s("displayTitle"), Blue)
                Act("取消指定") { d.selected = null }
            }
        }
        val blank = d.text.isEmpty() && !focused
        Box(
            Modifier.fillMaxWidth().weight(1f).background(Sheet).drawBehind {
                if (blank) {
                    val step = 26.dp.toPx()
                    var x = 0f
                    while (x < size.width) {
                        drawLine(Seal.copy(alpha = .1f), Offset(x, 0f), Offset(x, size.height))
                        x += step
                    }
                    var y = 0f
                    while (y < size.height) {
                        drawLine(Seal.copy(alpha = .1f), Offset(0f, y), Offset(size.width, y))
                        y += step
                    }
                    drawRect(
                        Mute,
                        style =
                            Stroke(
                                1.5.dp.toPx(),
                                pathEffect = PathEffect.dashPathEffect(floatArrayOf(10f, 8f)),
                            ),
                    )
                }
            },
            Alignment.Center,
        ) {
            androidx.compose.foundation.text.BasicTextField(
                d.text,
                { d.text = it },
                Modifier.fillMaxSize()
                    .onFocusChanged { focused = it.isFocused }
                    .border(1.dp, if (blank) Color.Transparent else if (focused) Seal else Ink)
                    .padding(12.dp),
                textStyle = TextStyle(color = Ink, fontSize = 15.sp, lineHeight = 22.sp),
            )
            if (blank)
                Column(
                    Modifier.verticalScroll(rememberScrollState()),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Title("粘贴文字，极速脱敏或还原", size = 20)
                    Note("纯本地不联网，自动识别脱敏或还原")
                    Act("粘贴文字") {
                        val value = runCatching { d.clip.paste() }.getOrNull()
                        if (value.isNullOrEmpty()) toast(ctx, "剪贴板没有文字") else d.text = value
                    }
                }
        }
        if (d.text.isNotEmpty()) {
            val count = d.text.codePointCount(0, d.text.length)
            if (count > 20000) Note("超过 2 万字，将先用纯规则识别", Ochre)
            if (auto) Note(if (d.selected == null) "检测到代号，将优先匹配还原" else "将按指定记录还原", Blue)
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Note("$count 字")
                Act("清空") { d.text = "" }
                if (auto) Act("按原文脱敏") { d.submit(true) }
                Act(if (auto) "自动还原" else "开始识别", Modifier.weight(1f), true) { d.submit() }
            }
        }
        if (!ime) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Act("选文件", Modifier.weight(1f)) { pick("doc") }
                Act(IMPORT_ACTION, Modifier.weight(1.35f)) { pick("key") }
            }
            Column(
                Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable { d.sheet = "使用边界" },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Note("纯本地离线，绝不联网 · 不支持 PDF/OCR", Pine)
                Note("仅限一般敏感文书，严禁涉密 ⓘ", Danger)
            }
        }
    }
}
