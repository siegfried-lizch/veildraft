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

@Composable
fun Settings(d: Desk) = Stack {
    val s = d.settings
    Title("识别方式")
    Line()
    Note("纯本地运行，不联网不上传")
    for ((key, label) in mapOf("ruleOnly" to "纯规则", "localLite" to "均衡识别")) {
        Act(label, Modifier.fillMaxWidth(), on = s.s("recognitionMode") == key) {
            d.pref("recognitionMode", key)
        }
        Note(if (key == "ruleOnly") "秒出省内存 · 仅靠规则，不加载模型" else "兼顾速度与准确度 · 内置 153 MB 本地模型")
    }
    if (d.engine.s("state") == "RuleOnlyDegraded") Note("已自动降级为纯规则", Ochre)
    Act("识别说明") { d.sheet = "识别说明" }
    Title("默认处理偏好")
    Line()
    Note("极速记录保留期")
    Strip {
        mapOf("OnExit" to "关闭即毁", "Days7" to "7 天", "Days30" to "30 天", "Manual" to "手动删除")
            .forEach { (key, t) ->
                Act(t, on = s.s("retention") == key) {
                    d.actionId = key
                    d.sheet = "调整保留期"
                }
            }
    }
    Strip {
        Checkbox(s.b("maskRegionsByDefault"), { d.pref("maskRegionsByDefault", it) })
        Body("默认替换地区名")
    }
    for (k in listOf("ratio", "quantity")) Strip {
        Body(numbers.getValue(k))
        for (mode in listOf("Pass", "Mask")) Act(
            modes.getValue(mode),
            on = s.s(k + "Mode") == mode,
        ) {
            d.pref(k + "Mode", mode)
        }
    }
    Act("全局词表") { d.rule() }
    Title("隐私与安全")
    Line()
    Strip {
        Switch(d.secure, { if (it) d.secure = true else d.sheet = "关闭防截屏" })
        Body("防截屏保护")
    }
    Note("已开启时会请求系统阻止截屏。部分定制系统可能不执行，请先用无敏感内容的页面验证。", Ochre)
    Note("还原剪贴板 2 分钟后尝试清空，注意第三方输入法云剪贴板风险。")
    Act("销毁全部", danger = true) { d.sheet = "销毁全部" }
    Title("使用边界与离线说明")
    Line()
    Boundaries()
    Body("素稿 1.0.0 · Apache-2.0")
    Note(if (d.ready) "本机自检通过" else "正在自检", Pine)
    Act("第三方声明") { d.licenses() }
}

@Composable
fun Panel(d: Desk) {
    when (val sheet = d.sheet) {
        "使用边界" -> Boundaries()
        "识别说明" -> {
            Body("纯本地离线，绝不联网。纯规则适合快速检查，均衡识别会额外提示人名、机构、地址和简称。")
            Body("万字内容可能需要十几秒，超过 2 万字先用纯规则。公文、投行、法律、财会和一般办公文书仍需人工核对。")
        }
        "第三方声明" -> SelectionNotices(d.notices)
        "换记录" -> {
            for (item in d.batches + d.packs) Act(item.title()) {
                d.sheet = ""
                d.pick(item.target())
            }
            if (d.batches.isEmpty() && d.packs.isEmpty()) Note("暂无可用记录")
        }
        "导出还原钥匙" -> Password(d)
        "关闭防截屏" -> {
            Body("关闭后允许截屏与录屏，可能将未脱敏原文保存在系统相册或云同步相册中。", Danger)
            Act("仍要关闭", danger = true) {
                d.secure = false
                d.sheet = ""
            }
        }
        "调整保留期" -> {
            Body("缩短期限可能立即清除过期记录，清除后无法还原。")
            Act("确认调整") {
                d.pref("retention", d.actionId)
                d.sheet = ""
            }
        }
        "全部清空",
        "立即销毁",
        "移除副本",
        "销毁全部" -> {
            Title("确认立即销毁本地记录？", Danger)
            if (sheet == "销毁全部") Body("将清空记录、项目副本、词表、偏好和临时文件。")
            Body("销毁后无法再还原对应批次的脱敏文件，且不可撤回。请确认已不再需要或已导出还原钥匙。")
            Act("确认销毁", danger = true) { d.erase(sheet) }
        }
        "全局词表" -> {
            Note("词表加密保存在本机，下次识别生效")
            var input by remember { mutableStateOf("") }
            Field(input, "请输入词条") { input = it }
            Strip {
                for ((k, t) in mapOf("Allow" to "总是放行", "Block" to "总是替换")) Act(
                    t,
                    enabled = input.isNotBlank(),
                ) {
                    d.rule(input, k)
                    input = ""
                }
            }
            for ((key, title) in mapOf("allow" to "总是放行", "block" to "总是替换")) {
                Title(title)
                for (term in d.rules.strings(key)) Row(
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(term, Modifier.weight(1f))
                    Act("移除") { d.rule(term, "Remove") }
                }
            }
        }
        else -> ReviewPanel(d)
    }
}

@Composable
fun SelectionNotices(value: String) {
    var index by remember { mutableIntStateOf(0) }
    val parts = remember(value) { value.chunked(3000) }
    if (parts.isEmpty()) return
    Strip {
        Act("上一页", enabled = index > 0) { index-- }
        Note("${index+1} / ${parts.size}")
        Act("下一页", enabled = index + 1 < parts.size) { index++ }
    }
    androidx.compose.foundation.text.selection.SelectionContainer { Body(parts[index]) }
}

@Composable
fun Boundaries() {
    Title("纯本地离线，绝不联网", Pine)
    Body(
        "所有识别、加密、脱敏与还原均在你的手机本地完成，不连接任何服务器，不上传任何文档、词条或使用记录。安卓版不申请任何网络权限，可在系统应用权限中直接核验。应用数据与密钥均已排除云备份。"
    )
    Title("不支持 PDF 涂黑与截图/扫描件 OCR")
    Body(
        "移动端仅支持 .docx、.xlsx、.pptx、.csv、.txt、.md 与纯文字。如需处理文字版 PDF 或执行单向涂黑，请使用素稿电脑版，或先复制 PDF 中的文字粘贴到此处处理。截图与拍照图片不会识别其中文字，请勿直接依赖本工具处理图片内容。"
    )
    Title("严禁用于国家秘密与涉密信息", Danger)
    Body("本工具仅适用于一般商业敏感与常规办公文书的辅助脱敏，严禁用于处理国家秘密、工作秘密或其他法定涉密信息，也不应替代单位规定的保密审查流程。", Danger)
    Title("第三方输入法云剪贴板风险")
    Body(
        "还原真实原文后，素稿会标记敏感内容并在 2 分钟后尝试清空剪贴板。若系统限制后台访问，将在返回时再检查。部分第三方输入法的剪贴板历史或云同步可能记录并上传文字。建议使用系统输入法、关闭云同步或改用文件导出。"
    )
    Title("单位安全管控（企业 MDM）隔离边界")
    Body("若你的手机或工作微信、钉钉、飞书由单位统一安全管控，系统可能会禁止将工作文件通过「用其他应用打开」或分享转交给未受管应用。素稿无法也不尝试绕过，遇到此类限制请改回电脑版处理。")
}
