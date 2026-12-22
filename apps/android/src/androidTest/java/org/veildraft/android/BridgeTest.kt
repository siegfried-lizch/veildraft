package org.veildraft.android

import android.content.ClipDescription
import android.content.ClipboardManager
import android.os.Build
import androidx.core.content.FileProvider
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class BridgeTest {
    private val app = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun regionReviewUsesOnlySuccessPayload() {
        check(app.packageName.endsWith(".dev"))
        Core.init(app)
        val source = obj("kind" to "Text", "text" to "江苏省发展和改革委员会位于江苏省。")
        val mask = Core.send("quick_inspect_input", obj("source" to source, "taskId" to "scan")).o("mask")
        val session = mask.s("quickSessionId")
        val plan = Core.send(
            "mask_plan_update",
            obj(
                "scanSessionId" to session,
                "planVersion" to mask.n("planVersion"),
                "action" to "toggle",
                "original" to "江苏省",
                "selected" to true,
            ),
        )
        val query = obj(
            "quickSessionId" to session,
            "planVersion" to plan.n("planVersion"),
            "taskId" to "region",
        )
        val args = Obj(query.toString())
            .put("amountMode", "Mask")
            .put("filePolicies", JSONArray())
            .put("excludedOriginals", JSONArray())
            .put("includedPublicOriginals", JSONArray())
        val failure = assertThrows(Failure::class.java) { Core.send("quick_export_masked", args) }
        assertEquals("ERR_RESIDUE_DETECTED", failure.error.s("code"))
        assertFalse(failure.error.toString().contains("江苏省"))
        val hit = Core.send("quick_get_export_review", query).list("hits").first()
        assertEquals("江苏省发展和改革委员会", hit.s("original"))
        assertTrue(hit.isNull("allowKey"))
        Core.send("mobile_cleanup_temp", obj("scope" to "All"))
        assertThrows(Failure::class.java) { Core.send("quick_get_export_review", query) }
    }

    @Test
    fun encryptedRoundtripAndCleanup() {
        check(app.packageName.endsWith(".dev"))
        val init = Core.init(app)
        assertFalse(init.o("quickSettings").b("memoryOnlyMode"))
        assertEquals("Days7", init.o("quickSettings").s("retention"))
        val input = "甲方星河能源有限公司向李律师支付120000元。📄"
        fun text(value: String) = obj("kind" to "Text", "text" to value)
        Core.send("mobile_update_runtime_state", Core.memory(app))
        val scan =
            Core.send("quick_inspect_input", obj("source" to text(input), "taskId" to "scan"))
        assertEquals("localLite", scan.o("nerEngine").s("activeMode"))
        val mask = scan.o("mask")
        val result =
            Core.send(
                "quick_export_masked",
                obj(
                    "quickSessionId" to mask.s("quickSessionId"),
                    "planVersion" to mask.n("planVersion"),
                    "taskId" to "export",
                    "amountMode" to "Mask",
                    "filePolicies" to JSONArray(),
                    "excludedOriginals" to JSONArray(),
                    "includedPublicOriginals" to JSONArray(),
                ),
            )
        assertFalse(result.b("memoryOnly"))
        assertFalse(result.s("maskedText").contains("120000"))
        assertTrue(result.s("maskedTextForAi").startsWith("【脱敏代号说明】"))
        val id = result.o("batch").getString("batchId")
        val pwd = java.util.UUID.randomUUID().toString()
        val key = Core.send("quick_export_key_file", obj("batchId" to id, "password" to pwd))
        val path = File(key.getString("outputPath"))
        val authority = app.packageName + ".results"
        assertTrue(FileProvider.getUriForFile(app, authority, path).path!!.startsWith("/result/"))
        val original = File(app.cacheDir, "inbox/synthetic.txt").apply { writeText(input) }
        assertThrows(IllegalArgumentException::class.java) {
            FileProvider.getUriForFile(app, authority, original)
        }
        Core.send("quick_delete_batch", obj("batchId" to id))
        val imported =
            Core.send(
                "quick_import_key_file",
                obj("path" to path.path, "password" to pwd, "persistToDisk" to true),
            )
        assertFalse(imported.o("batch").b("memoryOnly"))
        Core.init(app)
        val p =
            Core.send(
                "quick_preview_restore",
                obj(
                    "source" to text(result.s("maskedText")),
                    "targetKind" to "QuickBatch",
                    "targetId" to id,
                    "taskId" to "restore",
                ),
            )
        val saved =
            Core.send(
                "quick_save_restored",
                obj("quickRestoreSessionId" to p.s("quickRestoreSessionId")),
            )
        assertEquals(input, saved.s("restoredText"))
        assertEquals(0, Core.send("mobile_cleanup_temp").n("failedFiles"))
        assertFalse(original.exists())
        assertFalse(path.exists())
        Core.send("quick_delete_batch", obj("batchId" to id))
    }

    @Test
    fun sensitiveClipOwnership() {
        check(app.packageName.endsWith(".dev"))
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val mgr = app.getSystemService(ClipboardManager::class.java)
            val clip = Clipboard(app)
            scenario.onActivity { a ->
                assertTrue(
                    a.window.attributes.flags and
                        android.view.WindowManager.LayoutParams.FLAG_SECURE != 0
                )
                clip.write("合成文字", true)
                if (Build.VERSION.SDK_INT >= 33)
                    assertTrue(
                        mgr.primaryClipDescription!!
                            .extras!!
                            .getBoolean(ClipDescription.EXTRA_IS_SENSITIVE)
                    )
                assertTrue(clip.expire() in 118..120)
                clip.expire(true)
                assertTrue(clip.paste().isEmpty())
                clip.write("合成文字", true)
                mgr.setPrimaryClip(android.content.ClipData.newPlainText("另一次", "后写文字"))
                clip.expire(true)
                assertEquals("后写文字", clip.paste())
            }
        }
    }
}
