//! L2' 在规范化文本上找锚点。窗口只提供候选，必须通过左右边界和指称检查。
use super::{Hit, pattern};
use regex::Regex;
use std::sync::LazyLock;

static ANCHOR: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        // 先匹配完整主体，避免在银行、基金、公司等内部词上落锚。
        r"(?:股份有限公司|有限责任公司|有限公司|股份公司|集团公司|控股公司|合资公司|小额贷款公司)",
        r"|(?:有限合伙企业|合伙企业|律师事务所|会计师事务所|税务师事务所|资产评估事务所)",
        r"(?:\((?:特殊普通|普通|有限)合伙\))?",
        r"|\(有限合伙\)|有限合伙|资产管理计划|信托计划|资管计划",
        r"|(?<public>(?:证券|期货|产权|金融资产|股权|黄金)交易所",
        r"|(?:人民政府)?国有资产监督管理委员会|发展和改革委员会|发展改革委员会|发展改革委|卫生健康委员会|监察委员会|仲裁委员会|仲裁院|仲裁委|建设管理办公室|公证处",
        r"|人民法院|人民检察院|人民政府|公安局|国资委|发改委|证监会|证监局|银保监局|银监局",
        r"|(?:市场监督管理|市场监管|市监|金融监督管理|金融监管|地方金融管理|地方金融监督管理|",
        r"工商行政管理|工商|自然资源和规划|自然资源|财政|司法|税务|生态环境|商务|审计|",
        r"住房和城乡建设|住建|人力资源和社会保障|教育|民政|交通运输|统计|人社|卫生健康|金融|监管)(?:厅|局|分局))",
        r"|房地产投资信托基金|研究院|设计院|典当行|分公司|证券营业部",
        r"|(?<weak>私募(?:股权|证券)?投资基金|私募基金|产业投资基金|投资基金|产业基金|创投基金|",
        r"基金|信托|资管|商业保理|保理|融资担保|担保|小贷|融资租赁|租赁|典当|创投|银行|律所|会所|公司)"
    ))
});
static NATIONAL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        "国家审计署|中国人民银行|人民银行|中国证券监督管理委员会|",
        "国务院国有资产监督管理委员会|国务院国资委|国家金融监督管理总局|国家金融监管总局|",
        "国家发展和改革委员会|国家发改委|国家市场监督管理总局|国家税务总局|国家外汇管理局|",
        "中国银行保险监督管理委员会|中国银行业监督管理委员会|中国保险监督管理委员会|",
        "中国证券业协会|中国证券投资基金业协会|",
        "最高人民法院|最高人民检察院|最高法院|最高法|最高检|国务院|财政部|司法部|商务部|公安部|",
        "央行|(?:中国)?(?:证监会|银保监会|银监会|保监会)|[省市区县]?(?:国资委|发改委)|",
        "上交所|深交所|北交所|上期所|中金所|郑商所|大商所"
    ))
});
// 按词性分组，较长的词优先。保留名称里的“和”“向”等歧义首字。
static CUT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        // 书面动作要先吃掉完成助词，否则会只留下“了”。角色短语先于其中的单独动词。
        "(?:持有|受让|转让)人(?:范围|名册|资格|应当|应|须|可以|均可|均应|有权|同意|承诺)以|注资项目公司|",
        "关于召开|申请和|向第三方|原料药生产商|",
        "已阅读|准确评价|关连人士|原(?:材)?料生产商|供货商|",
        "(?:肯定|约定|反映|聘用|利用|使用|选取|采用|受让|委托|确定|决定|参考|拟定|认定|签订|",
        "先后设立|出资设立|设立|收购|接受|取得|持有|签署|并入)了|",
        "认真阅读|审阅了?|查阅了?|评定了?|维持|为规范|加上|",
        "评级机构|经办律师|已核查|承诺以?|同意以|投入以|",
        "前述股东|前述法人|股东名称|外部估值机构|第三方检测机构|",
        "受托管理人|出资方|发行人律师|资金拆借方|控股方|此外|拥有|现名|前述|以其|",
        "评估对象为|评级结果|汇缴|上缴|交由|租赁于|减持|增持|注资至|划拨至|汇入|",
        // 金融和履历中多字引导语先于单字介词。
        "我们审计了|审计了|主要基于|系基于|考虑到|评估结果以|控股子公司|所持子公司|关联公司|全资孙公司|曾用名|更名为|其中|",
        "曾任职于|历任|就职于|供职于|先后任职于|先后任|加入|",
        "主要经营业绩来源于|主要来源于|来源于|源于|主要包含|主要包括|包含|涵盖|",
        "全资及控股子公司|重要子公司|其子公司|核心子公司|主要子公司|参股子公司|下属子公司|子公司|孙公司|母公司|控股股东|实际控制人|",
        "成功发行|发行人|发行|承销商|承销|认购|申购|托管人|托管|成立|组建|发起设立|新设|",
        "出资设立|出资|受让方|受让|非公开协议转让|协议转让|转让给|转让至|转让方|转让|划入|并入|吸收合并|合并|",
        "聘任|委任|任命|选聘|解聘|或者|或|自|从|",
        // 任职、表头及股权关系。不能把“指”“任”“原”等单字作为任意位置的分隔符。
        "兼任|出任|受聘任职于|受聘于|受雇于|任职期间|登记于|鉴于|原名为|前身为|更名后为|",
        "经营主体是|经营主体为|主要是|主要有|采购于|购自|源自|注入至|注入|划归|转至|",
        "其关联方|关联方为|参股公司|股东及其|及其|第一大股东|新增供应商|新增客户|新增|",
        "中介机构|被评估单位|被投资单位|第三方中介机构|主承销商|保荐代表人|财务顾问|",
        // 动词
        "接受|包括|尚欠|需要|同意|支持|研究|设立|约定|显示|查明|提供|弥补|收购|增资|",
        "通知|联系|协调|提交至|提交|移交|抄送|致函|会同|发给|问过|寻找|去找|代表|征询|上报|另附|划给|划转|",
        // 裁判、尽调与公文动作
        "经审理查明|判令|责令|裁定|判决|诉请|起诉|诉至|受理|适用|不服|移送|转送|驳回|撤销|请求|报送至|上诉至|裁决|申请执行人|申请执行|执行|追加|诉|",
        "经核查|经核实|经查|核验|核准|确认|披露|投资设立|取得|获得|持有|持股|控制|投资于|",
        "转入|划至|支付给|支付|偿还|委托人|委托|授权|聘请|出具|签订|签署|报送|报请|报批|",
        "落实|贯彻|遵守|参阅|援引|请示|呈报|提请|要求|责成|指定|批准|批复|担任过|担任|任职于|任职|曾任|",
        // 介词
        "根据|依据|关于|来自|按照|通过|经过|依照|参照|遵照|针对|在|涉及|对于|就|据|向|将|由|为|系|对|经|",
        // 连词
        "以及|如果|若|与|和|及|并|",
        // 副词和助词
        "进一步|已经|分别|拟|已|未|应当|的|请|",
        // 时间、状态
        r"截至目前|截至|目前|此前|现任|现为|原为|原系|曾系|曾为|正在|先后|尚未|仍由|曾于|已于|",
        r"[0-9]{4} *年(?:度|末|初|[0-9]{1,2}月(?:[0-9]{1,2}日)?)?(?:至今任|被)?|",
        // 代词和限定词
        "下属|全资子公司|上述|本次|各类|有关|各|该|",
        // 角色及字段名
        "原审被告|原审原告|被执行人|被申请执行人|第三人|被申诉人|申诉人|",
        "被上诉人|上诉人|被申请人|申请人|原告|被告人|被告|债权人|债务人|担保人|受托人|甲方|乙方|开户行|收款单位|付款单位|借款人|贷款人|保荐机构|管理人"
    ))
});
static PREFIX: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?:[\p{Han}A-Za-z0-9·-]|\([\p{Han}A-Za-z0-9]{1,12}\)){2,48}$"));
static DEFINED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^ *\( *(?:以下简称|下称|简称|英文名|hereinafter)"));
static INVESTEE: LazyLock<Regex> = LazyLock::new(|| pattern(r"对(\p{Han}{2,8})的 *[A-Z] *轮投资"));

fn industry(s: &str) -> bool {
    [
        "公司", "企业", "集团", "基金", "控股", "发展", "管理", "咨询", "中心", "科技", "实业",
        "资本", "银行", "证券", "投资", "贸易", "智造", "技术", "信息", "产业", "建设", "工程",
        "能源", "电子", "工业", "商贸", "服务", "医疗",
    ]
    .iter()
    .any(|w| s.starts_with(w))
}

fn left(text: &str, floor: usize, end: usize, glossary: bool) -> Option<usize> {
    let window = text[floor..end]
        .char_indices()
        .rev()
        .nth(47)
        .map_or(floor, |(i, _)| floor + i);
    let prefix = PREFIX.find(&text[window..end])?;
    let base = window + prefix.start();
    // 序号只在左端处理。日期与任职语境分开，避免切掉“任”“于”开头的字号。
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^\([一二三四五六七八九十0-9]{1,4}\)"));
    static CAREER: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?:[年月日]|至[ \r\n]?今)[ ,\r\n]{0,4}$"));
    static DATE: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^[0-9]{0,2}(?:月至今任|月至今|月任|月|日)"));
    let mut start = base + NUMBER.find(prefix.as_str()).map_or(0, |m| m.end());
    for token in CUT.find_iter(prefix.as_str()) {
        // 机构内词和括号内限定词不能触发左切。
        let word = token.as_str();
        let after = &prefix.as_str()[token.end()..];
        let lead = text.get(start..base + token.start()).unwrap_or_default();
        if (matches!(word, "自" | "从" | "和" | "向")
            && super::region::inside_place(prefix.as_str(), token.start()))
            || (word == "投资于" && !lead.is_empty())
            || (word == "自" && after.starts_with(['控', '动', '然', '主', '贸', '由', '来', '营']))
            || (word == "从" && after.starts_with(['化', '江']))
            || (word == "和"
                && ((lead.is_empty() && start > base)
                    || (!lead.is_empty()
                        && (industry(after)
                            || after
                                .chars()
                                .next()
                                .is_some_and(|c| industry(&after[c.len_utf8()..]))))))
            || (word == "支付" && lead.ends_with("第三方") && industry(after))
            || (word == "系" && after.starts_with("统"))
            || (word == "经" && prefix.as_str()[..token.start()].ends_with("财"))
            || (word == "在" && after.starts_with('线'))
            || (word == "据" && prefix.as_str()[..token.start()].ends_with('数'))
            || after
                .find(['(', ')'])
                .is_some_and(|i| after[i..].starts_with(')'))
            || (word == "经" && after.starts_with(['济', '贸', '营', '纪']))
            || (word == "研究" && after.starts_with(['院', '服', '中']))
            || (word == "并" && after.starts_with("购"))
            || (matches!(word, "与" | "和")
                && (after.starts_with('(')
                    || (word == "和" && after.is_empty() && token.start() > 0)
                    || after.starts_with("衡")))
            || (word == "和"
                && (after.starts_with(['悦', '谐', '平', '信', '泰', '兴', '盛'])
                    || prefix.as_str()[..token.start()].ends_with("共")))
            || (word == "及" && after.starts_with(['时', '第']))
        {
            continue;
        }
        if matches!(word, "向" | "和")
            && (base + token.start() == start
                && ["审计了", "担任", "现任", "任职于", "控股子公司", "曾任"]
                    .iter()
                    .any(|lead| text[..start].ends_with(lead))
                || (matches!(&prefix.as_str()[..token.start()], "任" | "于")
                    && CAREER
                        .is_match(&text[text.ceil_char_boundary(base.saturating_sub(60))..base])))
        {
            continue;
        }
        if token.start() == 0
            && matches!(token.as_str(), "和" | "向")
            && (base == 0 || text[..base].ends_with([':', '\n', '|', '\t', ' ']))
        {
            continue;
        }
        start = base + token.end();
    }
    if text[..start].ends_with([' ', '年', '月', '\n'])
        && let Some(m) = DATE.find(&text[start..end])
        && (m.as_str().contains("任")
            || m.as_str().starts_with(|c: char| c.is_ascii_digit())
            || text[..start].ends_with(|c: char| c.is_ascii_digit()))
    {
        start += m.end();
    }
    if text[start..end].starts_with('日')
        && text[..start].ends_with(' ')
        && text[..start]
            .trim_end()
            .ends_with(|c: char| c.is_ascii_digit())
    {
        start += '日'.len_utf8();
    }
    if (start == 0 || text[..start].ends_with('\n'))
        && let Some((term, full)) = text[start..end].split_once('指')
        && term.chars().count() >= 2
        && full.starts_with(term)
    {
        start += term.len() + '指'.len_utf8();
    }
    if let Some(rest) = text[start..end].strip_prefix('年')
        && text[..start]
            .trim_end()
            .ends_with(|c: char| c.is_ascii_digit())
        && rest.chars().count() >= 2
    {
        start += '年'.len_utf8();
        if rest.starts_with(['度', '初', '末']) {
            start += '度'.len_utf8();
        }
    }
    // 释义栏、序号和任职区间常与全称连写。日期要有数字证据，保留带数字的字号。
    static LEAD: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^(?:释义项指|(?:[0-9]{1,2}月)?至今任|[0-9]{1,2}月任|[0-9]{1,2}月|[0-9]{1,2}日)")
    });
    if let Some(m) = LEAD.find(&text[start..end]) {
        start += m.end();
    }
    let context = &text[text.ceil_char_boundary(start.saturating_sub(60))..start];
    if text[start..end].starts_with('被') && text[..start].ends_with(['年', '月', '日']) {
        start += '被'.len_utf8();
    }
    if text[start..end].starts_with(['任', '于'])
        && CAREER.is_match(context)
        && !super::region::inside_place(&text[start..end], 0)
    {
        start += '任'.len_utf8();
    }
    // 行末的“公”与下一行的“司”仍属于上一列或前一个主体。
    if text[start..end].starts_with('司') && context.trim_end().ends_with('公') {
        start += '司'.len_utf8();
    }
    if text[start..end].starts_with('有') && context.trim_end().ends_with('持') {
        start += '有'.len_utf8();
    }
    if text[start..end].starts_with('是') && context.ends_with("合伙)") {
        start += '是'.len_utf8();
    }
    if text[start..end].starts_with('指')
        && !context.trim_end_matches(['|', '\t', ' ']).ends_with("名称")
        && (context.ends_with(['|', '\t'])
            || context.ends_with(':') && glossary
            || context.strip_suffix(':').is_some_and(|label| {
                [
                    "机构",
                    "公司",
                    "发行人",
                    "管理人",
                    "承销商",
                    "律师",
                    "保荐人",
                    "受托人",
                ]
                .iter()
                .any(|w| label.ends_with(w))
            })
            || context.ends_with(' ')
                && ["释义项", "申报方", "发行人", "机构", "公司"]
                    .iter()
                    .any(|w| context.trim_end().ends_with(w)))
    {
        start += '指'.len_utf8();
    }
    // 只考察当前词首，内部“创业投资”、字号用字和括号内限定语不参与切分。
    let stem = &text[start..end];
    if let Some(rest) = stem.strip_prefix("投资")
        && rest.chars().count() >= 4
        && !industry(rest)
        && !rest.starts_with('(')
    {
        start += "投资".len();
    } else if let Some(rest) = stem.strip_prefix('于')
        && rest.chars().count() >= 4
        && !context.ends_with([':', '|', '\t'])
        && !industry(rest)
        && !super::region::inside_place(stem, 0)
        && !rest
            .chars()
            .next()
            .is_some_and(|c| industry(&rest[c.len_utf8()..]))
    {
        start += '于'.len_utf8();
    }
    (text[start..end].chars().count() >= 2).then_some(start)
}

pub(super) fn complete_org(s: &str) -> bool {
    ANCHOR.find_iter(s).any(|m| {
        let stem = &s[..m.start()];
        m.end() == s.len()
            && stem.chars().count() >= 4
            && !industry(stem)
            && !generic(stem)
            && !stem.starts_with('(')
    })
}

fn continues(anchor: &str, tail: &str) -> bool {
    let words: &[&str] = match anchor {
        "银行" => &[
            "业", "卡", "账户", "账号", "理财", "存款", "贷款", "间", "流水",
        ],
        "创投" => &["资", "基金", "机构", "体系", "行业", "企业"],
        "公司" => &[
            "法", "章程", "债券", "治理", "账户", "股票", "股东", "制度", "债", "监管",
        ],
        "研究院" | "设计院" => &["校", "所", "类"],
        _ if anchor.ends_with("基金") => &[
            "会", "法", "业", "管理", "份额", "产品", "托管", "募集", "投资", "销售", "行业",
            "发展",
        ],
        _ if anchor.ends_with("担保") => &[
            "人", "责任", "合同", "金额", "业务", "能力", "措施", "方式", "要求",
        ],
        "资管" | "信托" | "保理" | "商业保理" | "租赁" | "融资租赁" | "小贷" | "典当" => {
            &[
                "业", "行业", "合同", "管理", "产品", "资产", "机构", "公司", "计划", "财产",
                "贷款", "关系",
            ]
        }
        _ => &[],
    };
    words.iter().any(|w| tail.starts_with(w))
}
pub(super) fn generic(stem: &str) -> bool {
    matches!(
        stem,
        "合作"
            | "住房"
            | "境外"
            | "境内"
            | "报表范围内子"
            | "商业"
            | "平台"
            | "标的"
            | "目标"
            | "专业化"
            | "区域"
            | "区域科"
            | "国有"
            | "开户"
            | "收款"
            | "付款"
            | "本地"
            | "关联"
            | "天使投资"
            | "上市"
            | "所属"
            | "其他"
            | "各地"
            | "有关"
            | "律师"
            | "行业"
            | "地方"
            | "相关"
            | "本市"
            | "政策性"
            | "金融"
            | "投资"
            | "大型"
            | "有限"
            | "股份"
            | "银行"
            | "集团"
            | "代理"
            | "合资"
            | "各级"
            | "各省"
            | "各市"
            | "各区县"
            | "本省"
            | "当地"
            | "本区"
            | "本县"
            | "上级"
            | "下级"
            | "全国"
            | "同级"
            | "融资"
            | "证券"
            | "私募"
            | "政府引导"
            | "其他企业"
            | "住所地"
            | "所在地"
            | "有管辖权"
            | "辖区"
            | "设备"
            | "房屋"
            | "财产"
            | "连带"
            | "信用"
            | "补充"
            | "合同"
            | "抵押"
            | "质押"
            | "反向"
            | "履行"
            | "承担"
            | "个人"
            | "员工"
            | "社会保险"
            | "社会保障"
    )
}
/// 不能仅凭一条释义就把电话号码、人名等任意字串升级为默认放行项。
pub(super) fn public_alias(term: &str) -> bool {
    static ABBREVIATION: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^(?:[A-Z]{2,10}|\p{Han}{1,8}(?:委|局|厅|部|院|所|会|政府|央行))$")
    });
    ABBREVIATION.is_match(term)
}

// 中间的行业词不能吃掉后面法人全称的起点。
static LEGAL_END: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"^(?:资|管理|资产管理|集团|投资|控股|服务|发展|科技|股份|\([一-龥]{2,8}\)){0,3}",
        r"(?:有限责任公司|有限公司|股份公司|集团公司|合伙企业|\(有限合伙\))"
    ))
});
static BRANCH: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"^(?:[一-龥A-Za-z0-9]{0,10}?|\([一-龥]{1,8}\))",
        r"(?:分公司|营业部|办事处|分所|分中心|中心支行|分行|支行)"
    ))
});

fn branch_end(tail: &str) -> usize {
    let Some(branch) = BRANCH.find(tail) else {
        return 0;
    };
    if CUT
        .find_iter(branch.as_str())
        .any(|m| !(m.as_str() == "经" && branch.as_str()[m.end()..].starts_with("济")))
        || branch.as_str().starts_with(['持', '原', '等', '或'])
    {
        return 0;
    }
    let mut end = branch.end();
    if branch.as_str().ends_with("分行")
        && let Some(next) = BRANCH.find(&tail[end..])
        && next.as_str().ends_with("支行")
        && !CUT.is_match(next.as_str())
    {
        end += next.end();
    }
    end
}

fn column_end(s: &str) -> bool {
    static HEADER: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?:在建工程|客户|基本信息|汇总情况|任职情况|职务|履历说明|简要履历|历史沿革|主要经历|简历|履历|损益情况|限售期限|关联方名称|评级结果|任职单位|公司名称|股东名称|序号|类别)$",
        )
    });
    HEADER.is_match(s)
}

// 只在相邻两行检查连续名称，限长、禁止跨列和跨句。
fn wrapped(text: &str, hits: &mut Vec<Hit>) {
    if !text.contains('\n') {
        return;
    }
    static CONTINUATION: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?:有限(?:责(?:任)?)?(?:公)?|股份?|集团?|事务|合伙|证券|银行|投资|科技|管理|建设|控股?|监督管|国有资|交易|产业|发展|服务|工程|能源|信息|智能|实业|经济开发区)$",
        )
    });
    static INTRO: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?:审计了|曾任|任职于|历任|担任|现任|月任|至今任|加入|股东为|更名为|经|指|原|[、为与由向])$",
        )
    });
    static END: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?:有限公司|有限责任公司|股份公司|合伙企业|事务所|合伙\)|分公司|分行|支行|营业部|委员会|交易所|监督管理局)$",
        )
    });
    // 只以原本完整出现过的全称佐证软换行，不让拼接结果继续扩散。
    let mut known = std::collections::BTreeMap::new();
    for h in hits.iter().filter(|h| h.kind == "org") {
        *known.entry(&text[h.start..h.end]).or_insert(0usize) += 1;
    }
    // 行尾的纯行业栏目与换行的字号分开处理。要求下一行的完整地名机构还在别处独立出现。
    static INDUSTRY_LABEL: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^(?:资产|基金|产业|股权|投资|创业|企业|管理|证券|服务|金融|科技|工程|建设|发展|能源|信息|实业|控股|智能|资本|咨询|集团|项目|评估|业务|经营|风险|担保|审计|融资|租赁|财务|保险|银行|交易){1,4}$",
        )
    });
    for (i, _) in text.match_indices('\n') {
        let before = text[..i].trim_end_matches('\r');
        let start = before
            .char_indices()
            .rev()
            .nth(64)
            .map_or(0, |(n, c)| n + c.len_utf8());
        let left = before[start..].rsplit('\n').next().unwrap();
        let right = text[i + 1..].split('\n').next().unwrap();
        let right = &right[..right.char_indices().nth(64).map_or(right.len(), |(n, _)| n)];
        let contiguous = |c: char| c.is_alphanumeric() || matches!(c, '(' | ')' | '·');
        if column_end(left) || !left.ends_with(contiguous) || !right.starts_with(contiguous) {
            continue;
        }
        let joined = format!("{left}{right}");
        let seam = left.len();
        for mut h in unwrapped(&joined) {
            if h.start >= seam || h.end <= seam {
                continue;
            }
            let a = &left[h.start..];
            let b = &joined[seam..h.end];
            if !END.is_match(&joined[h.start..h.end]) || !a.chars().chain(b.chars()).all(contiguous)
            {
                continue;
            }
            let complete = known.contains_key(&joined[h.start..h.end]);
            if !complete
                && known.get(b).is_some_and(|&count| count >= 2)
                && super::region::inside_place(b, 0)
                && (INDUSTRY_LABEL.is_match(a)
                    || (a.chars().count() == 2
                        && super::common_term(a)
                        && !super::region::inside_place(a, 0)
                        && !matches!(a, "中国" | "全国" | "国家" | "人民" | "国际")))
            {
                continue;
            }
            if !(complete
                || CONTINUATION.is_match(a)
                || (a.ends_with('有') && b.starts_with("限"))
                || (a.ends_with('事') && b.starts_with("务所"))
                || INTRO.is_match(&left[..h.start])
                || a.matches('(').count() > a.matches(')').count()
                || (a.ends_with(['支', '分']) && b.starts_with('行'))
                || b.starts_with("有限公司")
                || b.starts_with("有限责任公司")
                || b.starts_with("股份有限公司")
                || b.starts_with("律师事务所")
                || (a.ends_with(['市', '省']) && h.kind == "public"))
            {
                continue;
            }
            h.start += before.len() - left.len();
            h.end = i + 1 + (h.end - seam);
            hits.push(h);
        }
    }
}

pub(super) fn organizations(text: &str, compact: Option<&super::Compact>) -> Vec<Hit> {
    let mut hits = unwrapped(text);
    hits.extend(company_ranges(text).map(|r| Hit::new(r, "org")));
    wrapped(text, &mut hits);
    // 保留行列分隔语义，再补充被空白或不可见字符拆开的公司名。
    if let Some(view) = compact {
        for h in view.project(unwrapped(&view.text)) {
            let raw = &text[h.start..h.end];
            // 空行、释义表分隔符和字段标题是结构边界，不可吞入前一个字段。
            // 跨页拼接还会把控制字符带入映射本，导致整份文件无法登记。
            let compact_boundary = raw.contains(['\u{c}', '\u{b}'])
                || raw.split_whitespace().skip(1).any(|s| s == "指")
                || raw.contains("\n\n")
                || raw.contains("\r\n\r\n")
                || raw.split_whitespace().next().is_some_and(|s| {
                    s.chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | '(' | ')'))
                        || column_end(s)
                        || s == "理" && text[..h.start].ends_with('经')
                        || ["董事", "律师", "评估师", "情况", "机构", "经理"].contains(&s)
                        || s.ends_with('类') && s.starts_with(|c: char| c.is_ascii_digit())
                        || [
                            "方", "人", "单位", "顾问", "名称", "公司", "行", "指", "）", ")",
                        ]
                        .iter()
                        .any(|x| s.ends_with(x))
                });
            if raw.chars().any(crate::model::ignored)
                && !raw.contains(['\n', '\r'])
                && !compact_boundary
                && raw.len() <= 512
            {
                hits.push(h);
            }
        }
    }
    let titles: Vec<_> = TITLES.find_iter(text).collect();
    hits.retain(|h| {
        if h.kind != "public" {
            return true;
        }
        let i = titles.partition_point(|t| t.end() <= h.start);
        !titles
            .get(i)
            .is_some_and(|t| t.start() <= h.start && h.end <= t.end())
            && !DOCUMENT_NO.is_match(&text[h.end..])
    });
    super::longest(hits, text)
}

// “所”也可能是律所的简称，须由全称中的字号佐证。
pub(super) fn private_alias(full: &str, word: &str) -> bool {
    !super::common_term(word)
        && !matches!(
            word,
            "上市公司"
                | "监管机构"
                | "项目公司"
                | "本次发行"
                | "公共数据"
                | "本次交易"
                | "标的公司"
        )
        && !NATIONAL.is_match(word)
        && !ANCHOR
            .captures_iter(word)
            .any(|m| m.name("public").is_some())
        && (!public_alias(word)
            || (full.ends_with("事务所")
                && word.ends_with('所')
                && word
                    .strip_suffix('所')
                    .is_some_and(|stem| stem.chars().count() >= 2 && full.contains(stem))))
}

fn field_start(text: &str, pos: usize) -> bool {
    let prefix = text[..pos].trim_end_matches(' ');
    prefix.is_empty() || prefix.ends_with(['。', ';', ',', '|', '\t', '\n'])
}

// Short issuers require a place prefix and a bounded trade name. Only
// infrastructure platforms may omit the trade name altogether.
static COMPANY_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"^(?:[一-龥A-Za-z&&[^的与及由向在对和为是或年]]{1,6}(?:集团|控股|实业|资本|资产|信托|租赁|保理|财险|寿险)",
        r"|[一-龥&&[^的与及由向在对和为是或年]]{2,4}(?:",
        r"药业|医药|科技|电子|能源|电力|钢铁|化工|建材|置业|地产|航空|物流|环保|生物|光电|半导体|新材|智造|食品|酒业|乳业)",
        r"|[一-龥A-Za-z&&[^的与及由向在对和为是或年]]{0,6}(?:城投|产投|产控|交投|建投|城建|国投|发投|旅投|水投|农投|科投|金控|港务|交控|轨交|水务|城发|产发|高新投))",
        r"(?:控股集团|控股|集团)?"
    ))
});
static NON_NAME: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        "政府|财政|法院|检察|委员会|管理局|协会|大学|医院|学校|机关|发改委|监管|公安|国资委|金融局|税务局|",
        "全省|全市|全区|全县|省级|市级|区级|县级|某省|某市|地区|区域|企业|各地|各类|省内|市内|境内|省属|市属|",
        "经济|行业|相关|当地|支持|推动|设立|以及|国企|本地|国有资产|国有资本|辖区|市政建设"
    ))
});
// Match only after the place name: e.g. the last two characters of 盐城市
// are part of the place, not the generic modifier 城市.
static POLICY_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        "发展|推进|培育|打造|布局|建设|加快|大力|积极|着力|重点|持续|壮大|统筹|深化|改革|盛产|传统|形成|",
        "促进|鼓励|加强|完善|实施|开展|提升|优化|平台|南部|北部|东部|西部|中部|沿海|城市|地方"
    ))
});
static AFTER_NAME: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(?:$|[^\p{Han}A-Za-z0-9]|与|和|及|向|为|由|的|于|已|拟|将|是|在|等|或|作为|持有|签署|发行|发布|提供|成立|完成|负责|申请|出具|支付|投资于|旗下|董事|股东|公告|获得|收到|分别|本期|债券|诉称|答辩|认为|主张|负责人|公司|称|指出|表示)",
    )
});

fn company_end(text: &str, prefix: std::ops::Range<usize>) -> Option<usize> {
    let left = &text[..prefix.start];
    if left.ends_with(char::is_alphanumeric)
        && !left.ends_with([
            '由', '向', '为', '与', '和', '及', '对', '于', '在', '或', '将', '系', '至',
        ])
        && ![
            "发行人",
            "被告",
            "原告",
            "委托",
            "持有",
            "收购",
            "涉及",
            "包括",
        ]
        .iter()
        .any(|s| left.ends_with(s))
    {
        return None;
    }
    let rest = &text[prefix.end..];
    if rest.starts_with(['内', '外']) {
        return None;
    }
    // Do not count an administrative suffix as the first trade-name character
    // when the gazetteer also supplies the full prefix.
    if let Some(suffix @ ('省' | '市' | '区' | '县')) = rest.chars().next() {
        let full = &text[prefix.start..prefix.end + suffix.len_utf8()];
        if super::region::company_prefixes(full).any(|r| r == (0..full.len())) {
            return None;
        }
    }
    let tail = COMPANY_TAIL.find(rest)?;
    let end = prefix.end + tail.end();
    // A layout space before an institutional suffix is not a company boundary.
    static PUBLIC_TAIL: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^\s+(?:管理局|委员会|人民政府|财政局|发改委|国资委|人民法院|法院|人民检察院|检察院|行业协会|协会|大学|学校|医院|局|厅)",
        )
    });
    if NON_NAME.is_match(&text[prefix.start..end])
        || POLICY_WORDS.is_match(tail.as_str())
        || !AFTER_NAME.is_match(&text[end..])
        || PUBLIC_TAIL.is_match(&text[end..])
    {
        return None;
    }
    Some(end)
}

// For non-administrative port/river names require a strong corporate ending.
static LOCAL_TRADE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([一-龥][海江湾湖河])[一-龥]{2,6}(?:控股|集团)"));

fn company_ranges(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let local = LOCAL_TRADE
        .captures_iter(text)
        .map(|c| c.get(1).unwrap().range());
    super::region::company_prefixes(text)
        .chain(local)
        .filter_map(|prefix| {
            let start = prefix.start;
            Some(start..company_end(text, prefix)?)
        })
}

pub(super) fn regional_company(word: &str) -> bool {
    company_ranges(word).any(|r| r == (0..word.len()))
}

fn unwrapped(text: &str) -> Vec<Hit> {
    let mut hits = vec![];
    let mut floor = 0;
    let glossary = text.match_indices(":指").nth(1).is_some();
    for matched in ANCHOR.captures_iter(text) {
        let anchor = matched.get(0).unwrap();
        let suffix = anchor.as_str();
        let tail = &text[anchor.end()..];
        let weak = matched.name("weak").is_some();
        if anchor.start() < floor {
            continue;
        }
        // “创业投资”“投资管理”里的跨词短锚点不能提前移动 floor。
        if (suffix == "创投" && tail.starts_with('资'))
            || (suffix == "资管"
                && tail.starts_with('理')
                && text[..anchor.start()].ends_with('投'))
        {
            continue;
        }
        if (weak || matches!(suffix, "研究院" | "设计院" | "典当行") || suffix.ends_with("交易所"))
            && LEGAL_END.is_match(tail)
        {
            continue;
        }
        let branch = if suffix.ends_with("公司")
            || suffix.ends_with("交易所")
            || suffix.contains("事务所")
            || suffix == "银行"
        {
            branch_end(tail)
        } else {
            0
        };
        let start = left(text, floor, anchor.start(), glossary);
        let previous = floor;
        floor = anchor.end() + branch;
        let Some(mut start) = start else { continue };
        let candidate = &text[start..anchor.start()];
        let passive = candidate.starts_with('被')
            && !candidate.starts_with("被动")
            && ["合并", "收购", "控制", "吸收", "持有"]
                .iter()
                .any(|w| tail.starts_with(w));
        let mandate = candidate.starts_with('受') && tail.starts_with("委托");
        // 两家机构紧邻时，“代”须同时具备前一主体和后一谓语，单独表单或字号不切。
        let acting_for = candidate.starts_with('代')
            && !candidate.starts_with("代理")
            && !candidate.starts_with("代码")
            && !candidate.starts_with("代数")
            && !candidate.starts_with("代工")
            && hits
                .last()
                .is_some_and(|h: &Hit| h.kind == "org" && h.end == start)
            && [
                "向", "为", "支付", "垫付", "缴纳", "收取", "提供", "开具", "办理",
            ]
            .iter()
            .any(|w| tail.starts_with(w));
        if (passive || mandate || acting_for) && candidate.chars().count() >= 5 {
            start += '被'.len_utf8();
        }
        let stem = &text[start..anchor.start()];
        if continues(suffix, tail) || generic(stem) || (suffix == "银行" && stem.ends_with("人民"))
        {
            continue;
        }
        if matches!(
            (stem, suffix),
            (
                "贷款" | "现金" | "保证" | "全额" | "连带责任" | "对外" | "反",
                "担保"
            ) | ("贸易" | "项目", "融资担保")
                | ("经营" | "经营性" | "短期" | "长期" | "土地", "租赁")
                | ("应收" | "应付", "融资租赁")
                | ("下设", "合伙企业")
        ) {
            continue;
        }
        if weak && branch == 0 {
            let subject = suffix != "公司"
                && stem.chars().count() <= 5
                && [
                    "已于", "另有", "出具", "签署", "发布", "宣布", "完成", "拟于",
                ]
                .iter()
                .any(|w| tail.starts_with(w));
            let field = text[..start]
                .trim_end_matches(' ')
                .ends_with([':', '|', '\t'])
                && (tail.is_empty() || tail.starts_with(['|', '\t', '\r', '\n', '。']));
            // 仅在短字号或明确当事人引导下接纳金融简称。
            let named = !matches!(
                suffix,
                "公司" | "银行" | "创投" | "创投基金" | "律所" | "会所"
            ) && (stem.chars().count() == 2
                || [
                    "原告",
                    "被告",
                    "委托",
                    "申请人",
                    "受托人",
                    "上诉人",
                    "第三人",
                ]
                .iter()
                .any(|w| text[..start].ends_with(w)))
                && (tail.is_empty() || tail.starts_with([',', '。', '、', ';', '\n']))
                && ![
                    "发展", "开展", "提供", "设立", "推动", "支持", "投资", "从事", "引导", "其他",
                    "对外",
                ]
                .iter()
                .any(|w| stem.ends_with(w));
            if !subject && !field && !named && !DEFINED.is_match(tail) {
                floor = previous;
                continue;
            }
        }
        hits.push(Hit::new(
            start..floor,
            if matched.name("public").is_some() {
                "public"
            } else {
                "org"
            },
        ));
    }
    for m in NATIONAL.find_iter(text) {
        if m.as_str() == "最高法" && text[m.end()..].starts_with(['律', '规', '定']) {
            continue;
        }
        let mut end = m.end();
        if m.as_str().ends_with("银行") {
            let tail = &text[end..];
            if continues("银行", tail) {
                continue;
            }
            end += branch_end(tail);
        }
        hits.push(Hit::new(m.start()..end, "public"));
    }
    // 省略法人后缀的发行主体，须有字段、行业词和同字号的引号定义共同佐证。
    static ISSUER: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            r"(?:发行人|担保人|控股股东|标的公司) *: *(([一-龥]{2,6}?)",
            r"(?:城市建设投资集团|建设投资集团|城市发展集团|城投集团|城投|智能科技|科技集团|智能制造|电子科技))"
        ))
    });
    for c in ISSUER.captures_iter(text) {
        let full = c.get(1).unwrap();
        let stem = &c[2];
        let Some(def) = super::definitions::QUOTED.captures(&text[full.end()..]) else {
            continue;
        };
        let alias = def[2].trim_matches(['“', '”', '"']);
        if field_start(text, c.get(0).unwrap().start())
            && alias.starts_with(stem)
            && alias != full.as_str()
            && alias.chars().count() >= 3
            && !generic(stem)
            && !super::common_term(stem)
            && !NATIONAL.is_match(stem)
            && !ANCHOR.is_match(stem)
            && private_alias(full.as_str(), alias)
        {
            hits.push(Hit::new(full.range(), "org"));
        }
    }
    for c in INVESTEE.captures_iter(text) {
        let m = c.get(1).unwrap();
        if !generic(m.as_str()) && !m.as_str().ends_with("公司") {
            hits.push(Hit::new(m.range(), "org"));
        }
    }
    hits
}
pub(super) static TITLES: LazyLock<Regex> = LazyLock::new(|| pattern("《[^《》]{1,256}》"));
static DOCUMENT_NO: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^ *(?:公告|令|发|函|规|办发|通知) *(?:〔|\[|【|\(|第 *)[0-9]"));
const ROLE: &str = concat!(
    "法定代表人|法人代表|联系人|经办人|代理人|签字人|签署人|签名|负责人|董事长|",
    "见证人|证人|被告人?|原告|[甲乙丙丁]方代表|审判长|书记员|注册会计师|",
    "复核人|借款人|收款人|开户姓名|户名|制表人"
);
const VALUE: &str = r"(\p{Han}{2,4}?)(?:陈述|签署|签字|未到庭|出庭|负责|[ \t|,。;、\r\n()]|$)";
static FORM: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"(?:{ROLE}|经办|签字|制表|复核) *[:\t|][: \t]*{VALUE}"
    ))
});
static PERSON: LazyLock<Regex> = LazyLock::new(|| pattern(&format!("(?:{ROLE}) *{VALUE}")));
static ACTION: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?:交|经|跟|据|要求|烦请|指派|授权|通知|抄送|请向|请联系|请|由|收条系|系|委托)(\p{Han}{2,4}?)",
        r"(?:主持|整理|代为|负责|签收|签发|签署|担任|核对|核账|书面回复|回复|出具|办理|确认|出席|签约|协调|将|代收|抄送|说明|补交|核验|去找)"
    ))
});
// 说话人时间戳、职务释义和明确通知对象均需姓氏证据。
static NAMED_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:[0-2]?[0-9]:[0-5][0-9] +|(?:执行董事|董事长|监事|经理) *\| *指 *\| *|通知)(\p{Han}{2,4})(?:[:。;\n]|$)",
    )
});
static SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:^|[,。;\n]) *(\p{Han}{2,4}?)(?:已于|已就|已致函|提议|认为|代表|对估值|签收|汇总|向|诉|于[0-9]{4}年)",
    )
});
fn compound_name(s: &str) -> bool {
    [
        "欧阳", "司马", "上官", "诸葛", "夏侯", "司徒", "东方", "慕容", "令狐",
    ]
    .iter()
    .any(|w| s.starts_with(w))
}

fn looks_like_name(s: &str) -> bool {
    const SURNAMES: &str = "刘赵钱孙李周吴郑王冯陈褚卫蒋沈韩杨朱秦尤许何吕施张孔曹严华金魏陶姜戚谢邹喻柏水窦章云苏潘葛奚范彭郎鲁韦昌马苗凤花方俞任袁柳鲍史唐费廉岑薛雷贺倪汤滕殷罗毕郝邬安常乐于傅皮卞齐康伍余元顾孟平黄和穆萧尹姚邵汪祁毛禹狄米贝明臧计伏成戴宋茅庞熊纪舒屈项祝董梁杜阮蓝闵席季贾路娄江童颜郭林钟徐邱骆高夏蔡田樊胡凌霍万柯卢莫邓程陆白廖石崔丁曾龚程谭肖段邢龙叶黎易欧温赖侯邱邹汪龚贾丁";
    (s.chars().next().is_some_and(|c| SURNAMES.contains(c)) || compound_name(s))
        && !matches!(s, "公司" | "双方" | "平安" | "合同" | "本公司" | "有关人员")
}

fn person_word(word: &str) -> bool {
    !super::common_term(word)
        && !word.contains('某')
        && !word.starts_with(|c: char| {
            "的或及与和为系由对就一二三四五六七八九十不无未已拟应可须其该本各等".contains(c)
        })
        && !matches!(
            word,
            "待定" | "到庭" | "待指定" | "暂无" | "另行通知" | "待确认"
        )
        && ![
            "律师",
            "说明",
            "信息",
            "人员",
            "同意",
            "批准",
            "主要",
            "负责",
            "余额",
            "情况",
            "变更",
            "签字",
            "名单",
            "声明",
            "意见",
            "简历",
            "职责",
            "时间",
            "公司",
            "银行",
            "律所",
            "会所",
            "创投",
            "经理",
            "董事",
            "主任",
            "会计师",
            "董事会",
            "监事会",
            "委员会",
            "管理人员",
        ]
        .iter()
        .any(|x| word.ends_with(x))
}

// 弱证据单独收集，称谓、名单或表单在相同位置命中时永远优先。
pub(super) fn people(text: &str, hits: &mut Vec<Hit>) -> Vec<Hit> {
    let mut weak = vec![];
    for (re, needs_surname, prose) in [
        (&*FORM, false, false),
        (&*PERSON, true, true),
        (&*ACTION, true, true),
        (&*SUBJECT, true, true),
        (&*NAMED_FIELD, true, false),
    ] {
        let mut cursor = 0;
        while let Some(cap) = re.captures_at(text, cursor) {
            let name = cap.get(1).unwrap();
            let word = name.as_str();
            cursor = cap.get(0).unwrap().end();
            if !person_word(word) || needs_surname && !looks_like_name(word) {
                if name.start() > cap.get(0).unwrap().start() {
                    cursor = name.start();
                }
                continue;
            }
            // 无字段的叙述中，交易日、交易价格等不是“交 + 姓易的人”。
            let before = &text[..name.start()];
            if prose
                && ((word.chars().count() == 4
                    && !compound_name(word)
                    && SUBJECT.is_match(&cap[0]))
                    || word.ends_with(['的', '或', '及', '与', '等'])
                    || word.strip_suffix('如').is_some_and(super::common_term)
                    || (before.ends_with('交')
                        && word.starts_with('易')
                        && [
                            "在", "日", "价格", "双方", "对方", "事项", "金额", "各方", "完成",
                            "进行", "均",
                        ]
                        .iter()
                        .any(|w| word['易'.len_utf8()..].starts_with(w))))
            {
                continue;
            }
            if TITLE
                .find(word)
                .is_some_and(|m| m.end() == name.len() && m.start() > 0 && looks_like_name(word))
            {
                continue;
            }
            let h = Hit::new(name.range(), "person");
            if prose
                && !compound_name(word)
                && word.starts_with(|c: char| "余方高金平成项常计任单程费易安章石毛万".contains(c))
                && word.ends_with(|c: char| {
                    "项额量价率数期款金本份值方度表计级层端地面案证账税收支息变动".contains(c)
                })
            {
                weak.push(h);
            } else {
                hits.push(h);
            }
        }
    }

    // 不把“股东”之类的混合主体字段当作人名。限独立字段、完整姓名和明确姓氏。
    static SIGNATORY: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?m)(保荐代表人|签字会计师|签字律师|自然人股东|实际控制人姓名|实际控制人) *: *([一-龥]{3,4})(?:[。;,|\t\r]|$)",
        )
    });
    for cap in SIGNATORY.captures_iter(text) {
        let m = cap.get(2).unwrap();
        let word = m.as_str();
        if field_start(text, cap.get(0).unwrap().start())
            && looks_like_name(word)
            && person_word(word)
            && (word.chars().count() == 3 || compound_name(word))
            && !TITLE.is_match(word)
            && !NATIONAL.is_match(word)
            && !ANCHOR.is_match(word)
            && !public_alias(word)
            && !super::region::inside_place(word, 0)
            && !matches!(
                word,
                "高质量"
                    | "高水平"
                    | "高标准"
                    | "高管层"
                    | "自然人"
                    | "合伙人"
                    | "无变化"
                    | "不适用"
            )
        {
            // 实际控制人也可能是机构，裸字段只提供核对提示。
            let mut hit = Hit::new(m.range(), "person");
            hit.review = &cap[1] == "实际控制人";
            hits.push(hit);
        }
    }
    for cap in ROSTER.captures_iter(text) {
        let list = cap.get(1).unwrap();
        let mut start = list.start();
        let roster = text[list.end()..].starts_with("列席")
            || text[list.end()..].starts_with("出席")
            || text[list.end()..].starts_with("到庭")
            || text[list.end()..].starts_with("共同确认")
            || text[..list.start()].ends_with("抄送");
        for word in list.as_str().split('、') {
            let tail = &text[start + word.len()..];
            if looks_like_name(word)
                && !(word == "高级管" && tail.trim_start().starts_with("理"))
                && person_word(word)
                && !TITLE.is_match(word)
                && (roster || word.chars().count() <= 3 || compound_name(word))
                && !word.ends_with(['及', '与', '等', '的', '或'])
            {
                hits.push(Hit::new(start..start + word.len(), "person"));
            }
            start += word.len() + "、".len();
        }
    }
    for title in TITLE.find_iter(text) {
        let before = &text[..title.start()];
        let after = &text[title.end()..];
        // “总”可作称谓也可引出统计项。先识别跨边界的完整普通词。
        static TOTAL: LazyLock<Regex> = LazyLock::new(|| {
            pattern(concat!(
                r"^(?:[额量体数计则价值表部行包成称质]|股本|投资|资产|负\s*债|规模|收入|",
                r"资本|成本|利润|面积|金额|余额|支出|产值|产量|人数|公\s*司|工程师|书记|",
                r"会计师|建筑|债务|费\s*用|里程|长度|产能|规划|用地|融资|收益|净额)"
            ))
        });
        static JOB: LazyLock<Regex> = LazyLock::new(|| {
            pattern(concat!(
                r"(?:[兼副]|担任其|聘任了?|董事[或及]?|审计部|项目部?|高级|委员会|",
                r"贸易|导致|董事会|[一二三四五六七八九十]部|工程组|[曾现担]任)$"
            ))
        });
        if title.as_str() == "总" && (TOTAL.is_match(after) || before.ends_with("汇"))
            || JOB.is_match(before)
            || before.ends_with('任') && after.starts_with("工程师")
        {
            continue;
        }
        if title.as_str() == "律师" && text[title.end()..].starts_with("事务所") {
            continue;
        }
        // “工程经理”“资金总监”不能截成“程经理”“金总监”。
        let last = before.char_indices().rev().take(4).collect::<Vec<_>>();
        if last.iter().any(|&(i, _)| super::common_term(&before[i..])) {
            continue;
        }
        for (i, _) in last.into_iter().rev() {
            let word = &before[i..];
            if word.starts_with('程') && before[..i].ends_with('工') {
                continue;
            }
            let compound = compound_name(word);
            let len = word.chars().count();
            // “王总和李律师”中的连词不是第二个人的姓。
            if word.starts_with('和')
                && i > 0
                && !before[..i].ends_with(['，', ',', '。', '、', ':'])
            {
                continue;
            }
            if (compound || looks_like_name(word))
                && len <= if compound { 4 } else { 3 }
                && word.chars().all(|c| matches!(c, '\u{3400}'..='\u{9fff}'))
                && !word.contains("某")
                && !word.ends_with("公司")
                && (len == 1
                    || person_word(word) && !word.ends_with(['的', '或', '及', '等', '占', '在']))
            {
                let end = if len == 1 || (compound && len == 2) {
                    title.end()
                } else {
                    title.start()
                };
                hits.push(Hit::new(i..end, "person"));
                break;
            }
        }
    }
    // 同一张流水表按表头定位户名，不凭金额或列序猜测。
    let mut col = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let cells: Vec<_> = line.split(['|', '\t']).collect();
        if cells.len() < 2 {
            col = None;
        } else if let Some(i) = cells.iter().position(|v| {
            matches!(
                v.trim(),
                "对方户名" | "账户名称" | "户名" | "收款人姓名" | "姓名" | "复核人" | "经办人"
            )
        }) {
            col = Some(i);
        } else if let Some(i) = col
            && let Some(name) = cells.get(i).map(|s| s.trim())
            && (2..=4).contains(&name.chars().count())
            && person_word(name)
            && looks_like_name(name)
            && name.chars().all(|c| matches!(c, '\u{3400}'..='\u{9fff}'))
        {
            let start =
                offset + cells[..i].iter().map(|s| s.len() + 1).sum::<usize>() + cells[i].len()
                    - cells[i].trim_start().len();
            hits.push(Hit::new(start..start + name.len(), "person"));
        }
        offset += line.len();
    }
    weak
}

static ROSTER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:由|抄送|^|[,。;:\n])(?:由|抄送)?(\p{Han}{2,4}?(?:、\p{Han}{2,4}?)+)(?:列席|出席|到庭|共同确认|[,。;\n]|$)",
    )
});
static TITLE: LazyLock<Regex> =
    LazyLock::new(|| pattern("总经理|董事长|经理|律师|主任|总裁|总监|先生|女士|总"));

pub fn is_surname_title(word: &str) -> bool {
    TITLE.find(word).is_some_and(|m| {
        m.start() > 0 && m.end() == word.len() && word[..m.start()].chars().count() <= 2
    })
}
