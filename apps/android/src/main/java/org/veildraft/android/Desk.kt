package org.veildraft.android

import android.app.Application
import android.net.Uri
import androidx.compose.runtime.*
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import java.io.File
import java.util.UUID
import kotlinx.coroutines.*
import org.json.JSONArray

enum class Page {
    Home,
    Pick,
    Import,
    Match,
    Review,
    Restore,
    Done,
    Records,
    Settings,
}

class Desk(val app: Application) : AndroidViewModel(app) {
    var page by mutableStateOf(Page.Home)
    var busy by mutableStateOf("")
    var updating by mutableStateOf(false)
        private set
    var progress by mutableStateOf(Obj())
    var error by mutableStateOf<Obj?>(null)
    var sheet by mutableStateOf("")
    var ready by mutableStateOf(false)
    var text by mutableStateOf("")
    var settings by mutableStateOf(Obj())
    var engine by mutableStateOf(Obj())
    var rules by mutableStateOf(Obj())
    var batches by mutableStateOf(emptyList<Obj>())
    var packs by mutableStateOf(emptyList<Obj>())
    var selected by mutableStateOf<Obj?>(null)
    var uris by mutableStateOf(emptyList<Pair<Uri, String>>())
    var source by mutableStateOf(Obj())
    var path by mutableStateOf<File?>(null)
    var pack by mutableStateOf<Obj?>(null)
    var scan by mutableStateOf(Obj())
    var plan by mutableStateOf(Obj())
    var preview by mutableStateOf(Obj())
    var result by mutableStateOf(Obj())
    var shareKey by mutableStateOf<File?>(null)
    var notice by mutableStateOf("")
    var actionId by mutableStateOf("")
    var options by mutableStateOf(mapOf<String, String>())
    var policy by mutableStateOf(mapOf<String, String>())
    var hits by mutableStateOf(emptyList<Obj>())
    var reviewTask by mutableStateOf("")
    var samples by mutableStateOf(emptyList<Obj>())
    var focus by mutableStateOf<Term?>(null)
    var occurrences by mutableIntStateOf(0)
    var kept by mutableStateOf(emptySet<String>())
    var changed by mutableStateOf(false)
    var confirmed by mutableStateOf(emptySet<String>())
    var highlight by mutableStateOf("")
    var projectTab by mutableStateOf(false)
    var secure by mutableStateOf(true)
    var pickerMode = "doc"
    val clip = Clipboard(app)
    var seconds by mutableIntStateOf(0)
    private var task = ""
    private var retry: (() -> Unit)? = null
    private var idle: Job? = null
    private var expiry: Job? = null
    @Volatile private var cancelled = false
    var canCancel by mutableStateOf(false)
    val mask
        get() = scan.o("mask")

    val file
        get() = mask.list("files").firstOrNull()

    val risks
        get() = file?.list("risks").orEmpty().map { it.s("category") }

    val blocked
        get() =
            file?.optJSONObject("blockingError") != null ||
                ("EmbeddedOle" in risks && policy["olePolicy"] == null)

    val isFile
        get() = source.s("kind") == "Files"

    val restoring
        get() = result.has("report")

    val output
        get() = if (restoring) result else result.list("exportedFiles").firstOrNull() ?: Obj()

    fun expire(now: Boolean = false) {
        expiry?.cancel()
        seconds = runCatching { clip.expire(now) }.getOrDefault(-1)
        if (seconds > 0)
            expiry =
                viewModelScope.launch {
                    while (seconds > 0) {
                        delay(1000)
                        seconds = runCatching { clip.expire() }.getOrDefault(-1)
                    }
                }
    }

    private suspend fun call(cmd: String, p: Obj = Obj()) =
        withContext(Dispatchers.IO) { Core.send(cmd, p) }

    private fun launchWork(
        label: String = "正在处理…",
        cancelable: Boolean = false,
        inlineUpdate: Boolean = false,
        retryAction: (() -> Unit)? = null,
        body: suspend () -> Unit,
    ) {
        if (busy.isNotEmpty()) return
        retry = null
        // Keep the same single-flight guard for inline edits, back and export.
        updating = inlineUpdate
        busy = label
        cancelled = false
        canCancel = cancelable
        progress = Obj()
        task = UUID.randomUUID().toString()
        val id = task
        viewModelScope.launch {
            val ticker =
                if (cancelable)
                    launch {
                        while (isActive) {
                            delay(240)
                            val p =
                                runCatching {
                                        call("task_poll_progress", obj("taskId" to id))
                                            .o("progress")
                                    }
                                    .getOrNull() ?: break
                            if (task == id && p.length() > 0) {
                                progress = p
                                canCancel = p.b("cancellable")
                            }
                        }
                    }
                else null
            try {
                body()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error =
                    (e as? Failure)?.error
                        ?: obj(
                            "code" to "ERR_IO_FAILED",
                            "title" to "读写文件失败",
                            "message" to "请检查本机空间和文件权限。",
                        )
                if (
                    page == Page.Match &&
                        isFile &&
                        (cancelled ||
                            error?.s("code") in
                                setOf(
                                    "ERR_CANCELLED",
                                    "ERR_DOCUMENT_INVALID",
                                    "ERR_UNSUPPORTED_FORMAT",
                                ))
                ) {
                    if (runCatching { cleanup() }.isFailure)
                        error = obj("title" to "临时文件未完全清除，请重新打开素稿")
                    reset()
                }
                if (error?.s("code") == "ERR_EMBEDDED_OLE_BLOCKED") {
                    val cleared = runCatching { cleanup() }.isSuccess
                    reset()
                    error?.put(
                        "message",
                        if (cleared) "请先用电脑版剥离内嵌附件，再重新导入。" else "请重新打开素稿清理临时文件，再用电脑版剥离附件。",
                    )
                }
                if (route(error!!) == "重试") {
                    // An import, deletion or write may have committed before a cleanup failure.
                    retry =
                        when {
                            page == Page.Done && sheet.isEmpty() -> {
                                { launchWork { cleanup("Inbox") } }
                            }
                            page == Page.Import || sheet == "导出还原钥匙" -> null
                            retryAction != null -> retryAction
                            else -> {
                                { launchWork(label, cancelable, inlineUpdate, body = body) }
                            }
                        }
                }
            } finally {
                ticker?.cancel()
                busy = ""
                updating = false
                canCancel = false
            }
        }
    }

    val canRetry
        get() = retry != null

    fun again() {
        val f = retry
        retry = null
        f?.invoke()
    }

    fun cancel() {
        cancelled = true
        val id = task
        viewModelScope.launch(Dispatchers.IO) { Core.cancel(id.encodeToByteArray()) }
    }

    fun start(then: () -> Unit) =
        launchWork("正在准备本地识别模型…") {
            val info = withContext(Dispatchers.IO) { Core.init(app) }
            check(info.b("initialized") && info.b("selfCheckPassed") && info.b("offlineOnly"))
            settings = info.o("quickSettings")
            engine = info.o("nerEngine")
            cleanup()
            ready = true
            viewModelScope.launch {
                yield()
                then()
            }
        }

    fun release(reason: String) {
        if (ready)
            viewModelScope.launch {
                runCatching { call("mobile_release_model", obj("reason" to reason)) }
            }
    }

    private suspend fun cleanup(scope: String = "All") {
        if (call("mobile_cleanup_temp", obj("scope" to scope)).n("failedFiles") != 0)
            fail("临时文件未完全清除，请重新打开素稿")
    }

    private fun reset() {
        page = Page.Home
        text = ""
        path = null
        pack = null
        source = Obj()
        scan = Obj()
        hits = emptyList()
        reviewTask = ""
        plan = Obj()
        preview = Obj()
        result = Obj()
        selected = null
        focus = null
        changed = false
        kept = emptySet()
        confirmed = emptySet()
        samples = emptyList()
        uris = emptyList()
        sheet = ""
        notice = ""
        actionId = ""
        highlight = ""
        shareKey = null
        retry = null
    }

    fun home() = launchWork {
        cleanup()
        reset()
    }

    fun open(links: List<Uri>, mode: String = "") {
        if (links.isEmpty() || !ready) return
        if (links.size > 1)
            launchWork("正在读取文档…") {
                uris = withContext(Dispatchers.IO) { links.map { it to app.title(it) } }
                page = Page.Pick
            }
        else
            launchWork("正在读取文档…", true) {
                cleanup()
                val f =
                    withContext(Dispatchers.IO) { app.receive(links.first(), mode) { cancelled } }
                val target = selected
                reset()
                if (f.extension.lowercase() in keys) {
                    path = f
                    page = Page.Import
                } else {
                    selected = target
                    source = obj("kind" to "Files", "paths" to JSONArray(listOf(f.path)))
                    page = Page.Match
                    inspect()
                }
            }
    }

    fun submit(force: Boolean = false) =
        launchWork("正在识别敏感词与数据…", true) {
            source = obj("kind" to "Text", "text" to text)
            inspect(force)
        }

    fun rescan(force: Boolean = false, long: Boolean = false) =
        launchWork("正在识别敏感词与数据…", true) {
            selected = null
            inspect(force, long)
        }

    private suspend fun inspect(force: Boolean = false, long: Boolean = false) {
        idle?.cancel()
        call("mobile_update_runtime_state", Core.memory(app))
        if (cancelled) fail("已取消当前操作")
        if (selected != null && !force) {
            restore(selected!!)
            return
        }
        val r =
            call(
                "quick_inspect_input",
                obj(
                    "source" to source,
                    "taskId" to task,
                    "allowLargeTextModel" to long,
                    "supportsOleReview" to true,
                    "forceFlow" to if (force) "Mask" else null,
                ),
            )
        if (cancelled) fail("已取消当前操作")
        scan = r
        engine = r.o("nerEngine")
        changed = false
        kept = emptySet()
        notice =
            when {
                r.b("modelSkippedDueToLength") -> "正文超过 2 万字，已用纯规则快速识别"
                r.b("lowMemoryDegraded") -> "本机可用内存紧张，已自动改用纯规则"
                engine.s("state") == "RuleOnlyDegraded" -> "本地模型暂不可用，已改用纯规则"
                else -> ""
            }
        when (r.s("detectedFlow")) {
            "Mask" -> {
                plan = mask.getJSONObject("plan")
                options =
                    mapOf(
                        "amount" to "Mask",
                        "ratio" to settings.optString("ratioMode", "Pass"),
                        "quantity" to settings.optString("quantityMode", "Pass"),
                    )
                policy = buildMap {
                    if ("ImagesPresent" in risks) put("imagePolicy", "RemoveAllImages")
                    if ("WordRevisionsAndComments" in risks)
                        put("revisionPolicy", "MaskRevisionsKeepTrack")
                    if ("PptEmbeddedWorkbooks" in risks)
                        put("pptEmbeddedWorkbookPolicy", "MaskEmbeddedWorkbooks")
                }
                page = Page.Review
                if ("EmbeddedOle" in risks) sheet = "文档风险"
            }
            "Restore" -> {
                val m = r.o("restore")
                val p = m.optJSONObject("restorePreview")
                if (m.s("resolution") == "UniqueHighConfidence" && p != null) showRestore(p)
                else page = Page.Match
            }
            else -> {
                cleanup()
                reset()
                fail("暂不支持这种文件格式")
            }
        }
    }

    private fun showRestore(p: Obj) {
        preview = p
        confirmed = emptySet()
        page = Page.Restore
    }

    private suspend fun restore(t: Obj) {
        call("mobile_update_runtime_state", Core.memory(app))
        showRestore(
            call(
                "quick_preview_restore",
                obj(
                    "source" to source,
                    "taskId" to task,
                    "targetKind" to t.s("targetKind"),
                    "targetId" to t.s("targetId"),
                ),
            )
        )
    }

    fun pick(t: Obj) = launchWork("正在匹配历史外发记录…", true) { restore(t) }

    private suspend fun records() {
        batches = call("quick_list_batches").list("batches")
        packs = call("pack_list_readonly").list("packs")
    }

    fun history(choose: Boolean = false) = launchWork {
        records()
        if (choose) sheet = "换记录" else page = Page.Records
    }

    fun edit(vararg edits: Obj) = launchWork(inlineUpdate = true) {
        sheet = ""
        for (edit in edits) {
            plan =
                call(
                    "mask_plan_update",
                    edit
                        .put("scanSessionId", mask.s("quickSessionId"))
                        .put("planVersion", plan.n("planVersion")),
                )
            if (edit.s("action") == "toggle" && !edit.b("selected"))
                kept = kept + edit.s("original")
            changed = true
            if (plan.has("mergedInto")) notice = "已合并到“" + plan.o("mergedInto").s("original") + "”"
        }
    }

    fun context(row: Term, more: Boolean = false) = launchWork(inlineUpdate = true) {
        val offset = if (more) samples.size else 0
        val r =
            call(
                "quick_get_context_samples",
                obj(
                    "quickSessionId" to mask.s("quickSessionId"),
                    "original" to row.word,
                    "offset" to offset,
                    "limit" to if (more) 20 else 3,
                ),
            )
        focus = row
        samples = (if (more) samples else emptyList()) + r.list("samples")
        occurrences = r.n("totalOccurrences")
        sheet = "上下文"
    }

    private suspend fun reviewExport(args: Obj): Obj? {
        try {
            return call("quick_export_masked", args)
        } catch (e: Failure) {
            val code = e.error.s("code")
            val detail = e.error.o("detail")
            if (code !in setOf("ERR_REVIEW_CANDIDATES", "ERR_RESIDUE_DETECTED") ||
                !detail.has("planVersion")) throw e
            val review = call(
                "quick_get_export_review",
                obj(
                    "quickSessionId" to mask.s("quickSessionId"),
                    "taskId" to task,
                    "planVersion" to detail.n("planVersion"),
                ),
            )
            if (code == "ERR_REVIEW_CANDIDATES") {
                plan = review.getJSONObject("plan")
                changed = true
                reviewTask = task
                notice = "复查发现新敏感词，请确认后再导出"
            } else {
                hits = review.list("hits")
                if (hits.isEmpty()) throw e
                sheet = "残留拦截核对"
            }
            return null
        }
    }

    fun export(allow: Set<String> = emptySet()) {
        val restore = page == Page.Restore
        launchWork(
            if (restore) "正在还原…" else "正在复查导出内容是否有残留…",
            !restore,
            retryAction = { export() },
        ) {
            sheet = ""
            hits = emptyList()
            val policies = JSONArray()
            if (isFile) file?.let { policies.put(Obj(policy).put("fileId", it.s("fileId"))) }
            result =
                if (restore)
                    call(
                        "quick_save_restored",
                        obj(
                            "quickRestoreSessionId" to preview.s("quickRestoreSessionId"),
                            "confirmedSuspectIds" to JSONArray(confirmed),
                        ),
                    )
                else
                    reviewExport(
                        obj(
                            "taskId" to task,
                            "quickSessionId" to mask.s("quickSessionId"),
                            "planVersion" to plan.n("planVersion"),
                            "amountMode" to options["amount"],
                            "ratioMode" to options["ratio"],
                            "quantityMode" to options["quantity"],
                            "scaleRiskConfirmed" to
                                (options["amount"] == "Scale" &&
                                    settings.b("scaleWarningAcknowledged")),
                            "filePolicies" to policies,
                            "excludedOriginals" to JSONArray(),
                            "includedPublicOriginals" to JSONArray(),
                            "confirmedPublicResidueAllow" to JSONArray(allow),
                        ),
                    ) ?: return@launchWork
            page = Page.Done
            text = ""
            plan = Obj()
            scan = Obj()
            preview = Obj()
            focus = null
            samples = emptyList()
            source = obj("kind" to source.s("kind"))
            idle =
                viewModelScope.launch {
                    delay(60000)
                    release("IdleTimeout")
                }
            cleanup("Inbox")
        }
    }

    fun pref(name: String, value: Any, after: () -> Unit = {}) = launchWork {
        val r = call("app_update_settings", obj(name to value))
        settings = r.o("settings")
        engine = r.o("nerEngine")
        viewModelScope.launch {
            yield()
            after()
        }
    }

    fun rule(term: String = "", action: String = "") = launchWork {
        rules =
            if (action.isEmpty()) call("rules_get_global")
            else call("rules_quick_upsert", obj("term" to term, "action" to action)).o("rules")
        sheet = "全局词表"
    }

    var notices by mutableStateOf("")

    fun licenses() = launchWork {
        notices =
            call("app_read_notices").s("noticesText") +
                "\n" +
                app.assets.open("android-runtime.txt").bufferedReader().use { it.readText() }
        sheet = "第三方声明"
    }

    fun unlock(password: String) {
        val from = path
        val keyId = actionId
        launchWork("正在离线解密校验…", from?.extension.equals("veildraft-pack", true) && pack == null) {
            call("mobile_update_runtime_state", Core.memory(app))
            val params = obj("password" to password, "path" to from?.path)
            if (from == null) {
                val key = call("quick_export_key_file", params.put("batchId", keyId))
                sheet = ""
                shareKey = File(key.getString("outputPath"))
            } else if (from.extension.equals("veildraft-pack", true) && pack == null) {
                pack = call("pack_inspect_readonly", params.put("taskId", task))
            } else {
                val project = pack != null
                val id =
                    if (project)
                        call(
                                "pack_import_readonly",
                                obj(
                                    "packSessionId" to pack!!.s("packSessionId"),
                                    "overwriteSameProject" to true,
                                ),
                            )
                            .o("pack")
                            .s("projectId")
                    else
                        call(
                                "quick_import_key_file",
                                params.put("persistToDisk", settings.s("retention") != "OnExit"),
                            )
                            .o("batch")
                            .s("batchId")
                cleanup()
                reset()
                projectTab = project
                highlight = id
                page = Page.Records
                records()
            }
        }
    }

    fun erase(which: String) = launchWork {
        sheet = ""
        val r =
            when (which) {
                "立即销毁" -> call("quick_delete_batch", obj("batchId" to actionId))
                "移除副本" -> call("pack_delete_readonly", obj("projectId" to actionId))
                else ->
                    call(
                        "quick_clear_all_batches",
                        obj("scope" to "All", "includeReadonlyPacks" to (which == "销毁全部")),
                    )
            }
        if (r.n("failedCount") > 0 || !r.isNull("cleanupWarning")) fail("部分记录未清除，请重新检查")
        records()
        selected = null
        if (which == "销毁全部") {
            reset()
            rules = Obj()
            settings = call("app_get_settings").o("settings")
            secure = true
            expire(true)
        }
    }
}
