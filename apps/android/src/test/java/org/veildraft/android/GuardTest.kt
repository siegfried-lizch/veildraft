package org.veildraft.android

import java.io.ByteArrayOutputStream
import java.io.File
import org.junit.Assert.*
import org.junit.Test

class GuardTest {
    private val src = File("src/main/java/org/veildraft/android")

    @Test
    fun androidVersionMatchesGradle() {
        val gradle = File("build.gradle").readText()
        val version = Regex("""versionName\s+'([^']+)'""").find(gradle)!!.groupValues[1]
        assertTrue(File(src, "Settings.kt").readText().contains("""Body("素稿 $version · Apache-2.0")"""))
        assertTrue(File(src, "Core.kt").readText().contains(""".put("appVersion", "$version")"""))
    }

    @Test
    fun releaseOnlyEligibleTagsAndHighlightAllMatches() {
        val rows = listOf(
            ReleaseKey("A", "A", false), ReleaseKey("A", "A", false),
            ReleaseKey("B", "B", true), ReleaseKey(" ", "", false),
            ReleaseKey("C", "C", false), ReleaseKey("", "C", false),
        )
        assertEquals(setOf("A"), residueKeys(rows))
        val text = highlightedResidue("📎青江与青江", "青江")
        assertEquals("📎青江与青江", text.text)
        assertEquals(listOf(2, 5), text.spanStyles.map { it.start })
        assertTrue(highlightedResidue("正文", "").spanStyles.isEmpty())
    }

    @Test
    fun previewHighlightsOnlyCompleteReplacementTags() {
        val tags = listOf("[公司AB简称2异体1]", "[原文2]", "[比率3]", "[金额1]", "[地区A]")
        val text = tags.joinToString(" ，") + "[公司A非代号][数值1"
        assertEquals(tags, previewTags.findAll(text).map { it.value }.toList())
    }

    @Test
    fun rejectPathAndMisleadingNames() {
        for (name in
            listOf(
                "",
                "..",
                "../x.txt",
                "/root.txt",
                ".vault",
                "a\\b.csv",
                "a\u0000.txt",
                "x\u202Etxt.md",
                "文".repeat(71),
            )) assertFalse(name, validName(name))
        assertTrue(validName("某合同 1.docx"))
    }

    @Test
    fun streamBoundaryAndCancel() {
        val input = ByteArray(65537) { 1 }
        val out = ByteArrayOutputStream()
        boundedCopy(input.inputStream(), out, 65537) { false }
        assertArrayEquals(input, out.toByteArray())
        out.reset()
        assertThrows(Failure::class.java) { boundedCopy(input.inputStream(), out, 65536) { false } }
        assertEquals(65536, out.size())
        out.reset()
        assertThrows(Failure::class.java) { boundedCopy(input.inputStream(), out, 65537) { true } }
        assertEquals(0, out.size())
    }

    @Test
    fun errorCoverage() {
        val desktop = File("../desktop/src/lib/errors.ts").readText()
        for (m in Regex("""(?m)^  (\w+): "[a-zA-Z]+",""").findAll(desktop)) {
            val name = m.groupValues[1]
            if (name.startsWith("ERR_")) assertTrue(name, name in codes)
            else if (name.first().isUpperCase()) assertTrue(name, name in reasons)
        }
        assertEquals(44, reasons.size)
        assertEquals("知道了", reasons["Overlap"])
        assertEquals("导入钥匙或交接包", codes["ERR_QUICK_BATCH_NOT_FOUND"])
        assertEquals(IMPORT_ACTION, codes["ERR_QUICK_BATCH_UNDECRYPTABLE_FOREIGN_HOST"])
        assertTrue(codes.values.all { it == IMPORT_ACTION || it.length <= 6 })
    }

    @Test
    fun paperCopy() {
        val bad =
            Regex(
                """隐匿|[(（]弱[)）]|(?<!其他)定量|等比例缩放|便携模式|标准模式|AI 人名|精细识别|ONNX|\b(?:ORT|OOM|age|FFI)\b|XNNPACK|Jetsam|scrypt|C ABI|JSON|Share Extension|FileProvider|ContentResolver|Keystore|Keychain|FLAG_SECURE|UTF-16"""
            )
        val ui =
            listOf("MainActivity", "Settings", "Results", "Review").joinToString("\n") {
                File(src, "$it.kt").readText()
            }
        for (m in Regex("""\"([^\"\n]*)\"""").findAll(ui)) {
            val t = m.groupValues[1]
            if (t.any { it in '一'..'龥' }) assertFalse(t, bad.containsMatchIn(t))
        }
        for (m in Regex("""Act\("([^"]+)"""").findAll(ui)) assertTrue(
            m.value,
            m.groupValues[1].length <= 6,
        )
        for (t in listOf("纯本地离线，绝不联网", "严禁用于国家秘密", "第三方输入法", "不支持 PDF", "单位安全管控")) assertTrue(
            t,
            t in ui,
        )
    }

    @Test
    fun readableSize() {
        assertEquals("0 KB", fileSize(0))
        assertEquals("1 KB", fileSize(1))
        assertEquals("48 KB", fileSize(48 * 1024))
        assertEquals("1.5 MB", fileSize(1536 * 1024))
    }

    @Test
    fun numericDefaults() {
        assertEquals(2, plannedCount(7, 2, 1, false))
        assertEquals(6, plannedCount(7, 2, 1, true))
        assertEquals(2, plannedCount(7, 2, 6, true))
        assertEquals(0, plannedCount(7, 0, 1, false))
    }

    @Test
    fun mobileLabelSyntax() {
        assertTrue(labels.containsMatchIn("致【公司A】"))
        assertTrue(labels.containsMatchIn("[金额10]"))
        assertFalse(labels.containsMatchIn("文档[2026]"))
    }
}
