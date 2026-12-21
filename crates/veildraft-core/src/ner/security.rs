//! 只在规范化文本中取区间。代码的市场、字段、括注和表头是独立的语境证据。
use super::{Hit, pattern};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Column {
    Code,
    HongKong,
    Name,
}

static FIELD: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?:证 *券|股 *票|股份|债 *券|债项|债务融资工具|转债|优先股|ABS|[ABH] *股|港股|",
        r"上市|港交所|交易所(?:市场)?|银行间(?:债券)?(?:市场)?|沪市|深市|沪股通|深股通|港股通|交易|挂牌)",
        r" *(?:交易|证券)? *(?:代 *[码号]|简 *称)(?: *\((?:港股|银行间|交易所|[ABH]股)\))?"
    ))
});

pub(crate) fn column(label: &str) -> Option<Column> {
    let label = label.trim().trim_end_matches([':', '：']);
    let m = FIELD.find(label)?;
    if m.end() != label.len()
        || !matches!(
            &label[..m.start()],
            "" | "本期" | "本次" | "本期债券" | "本期债项" | "可" | "受评" | "公司"
        )
    {
        return None;
    }
    Some(if label.ends_with('称') {
        Column::Name
    } else if label.contains("港股")
        || label.contains("港交所")
        || label.contains("股份代号")
        || label.contains('H')
    {
        Column::HongKong
    } else {
        Column::Code
    })
}

// 先吃完整的数字和市场，不能把不合法后缀、日期或金额退化为前六位。
static CODE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)(?-u:\b)(?:[0-9]{3}X{3}\.(?:SH|SZ|BJ)|(?:SH|SZ|BJ)[0-9]{6}|HK[0-9]{4,5}|",
        r"[0-9]{6} *\. *(?:SH|SS|SZ|BJ)|[0-9]{4,5} *\. *HK|",
        r"[0-9]{6,9} *\. *IB|[0-9]{4,9})(?-u:\b)"
    ))
});
static SERIAL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:流水(?:编号|号)?|订单|凭证|合同|协议|交易编号|单据|编号|序号|日期|邮编|批次)(?:编号|号码?|代码)? *(?:为|是)?[: (\t\r\n]*$",
    )
});
static CODE_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:代 *[码号](?: *\((?:港股|银行间|交易所|[ABH]股)\))?)(?:为|是)?[: \t]*(?:\r?\n *)?$",
    )
});
fn valid_code(value: &str, field: Option<Column>) -> bool {
    // 市场标记不能把日期变成合法号码。示例中的 XXX 只为相邻简称提供证据。
    let digits = value
        .trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .split([' ', '.'])
        .next()
        .unwrap_or("");
    if value.contains(['X', 'x']) {
        return false;
    }
    let market = value != digits;
    match digits.len() {
        4 | 5 => {
            market
                || (matches!(field, Some(Column::HongKong))
                    && !(digits.len() == 4 && digits.starts_with("20")))
                || (field.is_some() && digits.len() == 5 && digits.starts_with('0'))
        }
        6 => {
            !(digits.starts_with("20") || digits.starts_with("19"))
                || !("01"..="12").contains(&&digits[4..])
        }
        8 => !super::structured::valid_date(digits.as_bytes()),
        7 => market,
        9 => true,
        _ => false,
    }
}

static NAME: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(?:\*?ST|[NC])?[\p{Han}A-Za-z0-9]{2,12}(?:-[A-Z]{1,3})?$"));
static GENERIC: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"代码|代号|简称|编号|交易所市场|银行间市场|号文|批次|期次|报告|序号|日期|评级|流水|发行人|本公司|标的股票|本次发行|债券|债项|",
        r"公司债|可转债|企业债|政府债|地方债|国债|金融债|信用债|利率债|专项债|",
        r"可交换债|负债|偿债|还债|发债|举债|借债|欠债|转股|普通股|优先股|",
        r"票据|融资券|定向工具|资产支持证券|不适用|不涉及|无变动|未披露|暂无|未定|待定|暂未|无相关|上市公司|详见|股市场|类份额|轮融资|",
        r"(?:层次|档次|人次|车次|场次|架次|频次|班次|轮次|顺次|位次)$|",
        r"^(?:隐性|一般|永续|次级|民间|夫妻|个人|连带|地方|政府|共同|有息|无息)债$|",
        r"^(?:C(?:语言|端|类|轮|区|栋|座|组|级|标段|型|楼|段|单元)|N(?:个|年|次|月|期|天|倍|份|件|种|组|项|人|台|箱)|(?:本期|本次|发行|本|该)转债)|",
        r"^(?:对照|稳定|负面|正面|证券|股票|港股|转债|交易所|银行间|合计|小计|名称|",
        r"本期|本次|本年|本月|本息|金额|数量|时间|发行|交易|上市|证券名称|普通|其他|其中|",
        r"人民币|[ABH]股|[一二三四五六七八九十]+次)$"
    ))
});
pub(super) fn generic(word: &str) -> bool {
    GENERIC.is_match(word)
}

// 项目目录和条款也会出现“年份 + 汉字 + 序号”，即使挨着数字也不能互证。
fn non_issue(word: &str) -> bool {
    static ORDINARY: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            r"^[123][0-9](?:[年月日时分秒条件份项个号]|",
            r"\p{Han}{0,6}(?:项目|工程|公文|合同|协议|附件|条款|采购|清单|任务|卷宗|案卷|标段|批号|材料|会议|目录|文件|年度|季度|小时|分钟))"
        ))
    });
    word.chars().all(|c| !c.is_ascii_alphabetic()) && ORDINARY.is_match(word)
}

fn valid_name(word: &str) -> bool {
    NAME.is_match(word)
        && word.chars().filter(|c| !c.is_ascii()).count() >= 2
        && !generic(word)
        && !non_issue(word)
}

static EXPLICIT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"^(?:(?:为|是)[: \t]*|[: \t]+|\r?\n *)(?:\r?\n *)?[“"「]?([*\p{Han}a-zA-Z0-9-]{2,16})"#,
    )
});
fn fields(text: &str, hits: &mut Vec<Hit>) {
    for field in FIELD.find_iter(text).filter(|m| m.as_str().ends_with('称')) {
        if let Some(c) = EXPLICIT.captures(&text[field.end()..]) {
            let m = c.get(1).unwrap();
            let end = field.end() + m.end();
            if valid_name(m.as_str())
                && !text[end..].starts_with(|c: char| c.is_alphanumeric() || c == '-')
            {
                hits.push(Hit::new(field.end() + m.start()..end, "security_name"));
            }
        }
    }
}

static BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?:^|[\s:;,、。|“「])([*\p{Han}a-zA-Z0-9-]{2,16})",
        r"(?: *\( *(?:(?:证券|股票|债券|债项)?代码 *: *)?|[ \t|]+)$"
    ))
});
static AFTER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(?: *\( *([*\p{Han}a-zA-Z0-9-]{2,16}) *\)|[ \t|]+([*\p{Han}a-zA-Z0-9-]{2,16})(?:[ \t|,;。\r\n]|$))",
    )
});
static BARE_PAIR: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?:科技|实业|股份|控股|集团|能源|智造|新材|转债|优[0-9]{2}|[A-Z]+[0-9]{1,3})$|^\*?ST")
});

// 裸数字括注还需匹配相应市场的常见代码段，避免“普通词（流水号）”互相触发。
fn paired_name(name: &str, code: &str, delimited: bool) -> bool {
    static STOCK: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[NC]\p{Han}{2,4}$"));
    static ISSUE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^[123][0-9]\p{Han}{2,8}(?:[0-9]{2}|(?:MTN|SCP|CP|PPN|ABN|ABS|GN|[GYKDV])[0-9]{1,3})$",
        )
    });
    static BOND_CODE: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^(?:(?:1[1345789]|24)[0-9]{4}|[012][0-9]{8})$"));
    if ISSUE.is_match(name) {
        return BOND_CODE.is_match(code);
    }
    if !delimited {
        return false;
    }
    if STOCK.is_match(name) {
        return code.len() == 6
            && ["00", "30", "60", "68", "83", "87", "92"]
                .iter()
                .any(|p| code.starts_with(p));
    }
    if name.ends_with(['债', '次']) && !name.ends_with("转债") {
        return BOND_CODE.is_match(code);
    }
    BARE_PAIR.is_match(name)
}

fn code_field(left: &str) -> Option<Column> {
    static INDIRECT: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?:股票|债券|债项|证券|评级对象) *\( *$|(?:股票|证券|债券|债项)简称[: ]*[^。;\r\n]{2,16} *, *$",
        )
    });
    let f = CODE_FIELD.find(left)?;
    if let Some(label) = FIELD
        .find_iter(left)
        .last()
        .filter(|x| x.start() <= f.start() && x.end() > f.start())
    {
        return column(label.as_str());
    }
    INDIRECT
        .is_match(&left[..f.start()])
        .then_some(Column::Code)
}

fn codes(text: &str, hits: &mut Vec<Hit>) {
    static LEAD: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^(?:主要由|发行人|上市公司|控股股东|持有|受评主体|投资于|包括|子公司|关于)")
    });
    static FOLLOW: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^[ ,;(]*简称 *: *([*\p{Han}A-Za-z0-9-]{2,12})(?:[ ,;。)\r\n]|$)")
    });
    let mut previous = None;
    for m in CODE.find_iter(text) {
        let base = text.ceil_char_boundary(m.start().saturating_sub(160));
        let left = &text[base..m.start()];
        let right = &text[m.end()..];
        if SERIAL.is_match(left)
            || left.ends_with(['.', '-', '_'])
            || right.starts_with(['.', '-', '_', '条', '款', '年', '月', '日', '号'])
            || right
                .trim_start_matches(' ')
                .starts_with(['%', '元', '万', '亿'])
        {
            continue;
        }
        // 只把前一项的代码语境传给紧邻的同列枚举。
        let field = code_field(left).or_else(|| {
            previous
                .filter(|&end| {
                    m.start() - end <= 16
                        && matches!(
                            text[end..m.start()].trim_matches([' ', '\t']),
                            "、" | "," | "/"
                        )
                })
                .map(|_| Column::Code)
        });
        let value = m.as_str();
        let masked = value.contains(['X', 'x']);
        if !masked && !valid_code(value, field) {
            continue;
        }
        let market = value.bytes().any(|c| c.is_ascii_alphabetic());
        let mut paired = false;
        if let Some(c) = BEFORE.captures(left) {
            let raw = c.get(1).unwrap();
            let name = LEAD.replace(raw.as_str(), "");
            let gap = &left[raw.end()..];
            let paren = gap.contains('(');
            if !SERIAL.is_match(&left[..raw.start()])
                && valid_name(&name)
                && (market
                    || (paren && field.is_some())
                    || paired_name(&name, value, paren || gap.contains(['\t', '|'])))
                && (!paren || right.trim_start().starts_with([')', ',', '、', ';']))
            {
                let end = base + raw.end();
                hits.push(Hit::new(end - name.len()..end, "security_name"));
                paired = true;
            }
        }
        if let Some(c) = AFTER.captures(right) {
            let name = c.get(1).or_else(|| c.get(2)).unwrap();
            if valid_name(name.as_str())
                && (market
                    || (c.get(1).is_some() && field.is_some())
                    || paired_name(
                        name.as_str(),
                        value,
                        right[..name.start()].contains(['(', '\t', '|']),
                    ))
            {
                hits.push(Hit::new(
                    m.end() + name.start()..m.end() + name.end(),
                    "security_name",
                ));
                paired = true;
            }
        }
        if !masked && (field.is_some() || market || paired) {
            previous = Some(m.end());
            hits.push(Hit::new(m.range(), "security"));
            if let Some(c) = FOLLOW.captures(right) {
                let name = c.get(1).unwrap();
                if valid_name(name.as_str()) {
                    hits.push(Hit::new(
                        m.end() + name.start()..m.end() + name.end(),
                        "security_name",
                    ));
                }
            }
        }
    }
}

// 数字尾短称需直接的债券语境。列表只沿相邻分隔符延续，不跨句或跨行传播。
fn bonds(text: &str, hits: &mut Vec<Hit>) {
    static ISSUE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            r"(?-u:\b)[123][0-9](\p{Han}{2,8}?)(?:([0-9]{2})|",
            r"(?:MTN|SCP|CP|PPN|ABN|ABS|GN)[0-9]{1,3}|[GYKDV][0-9]{1,2})(?-u:\b)"
        ))
    });
    static LEAD: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            r"(?:债券|债项|债券清单|债券简称|债项简称|募集说明书|评级对象|跟踪评级|",
            r"本期发行债券|债券名称|付息兑付)(?:包括|为|是|如下)?[ :“「(]*$"
        ))
    });
    static TAIL: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^ *[”」)]? *(?:的)?(?:债项评级|债券评级|到期兑付|付息|兑息|还本付息)")
    });
    let mut previous = None;
    for c in ISSUE.captures_iter(text) {
        let m = c.get(0).unwrap();
        let before = &text[text.ceil_char_boundary(m.start().saturating_sub(100))..m.start()];
        let after = &text[m.end()..];
        if SERIAL.is_match(before)
            || generic(&c[1])
            || after.starts_with([
                '日', '月', '年', '分', '秒', '天', '元', '%', '条', '款', '项',
            ])
        {
            continue;
        }
        if c.get(2).is_some() {
            let listed = previous.is_some_and(|end| {
                m.start() - end <= 16
                    && matches!(text[end..m.start()].trim_matches(' '), "、" | "," | "/")
            });
            if non_issue(m.as_str()) || !(listed || LEAD.is_match(before) || TAIL.is_match(after)) {
                continue;
            }
        }
        hits.push(Hit::new(m.range(), "security_name"));
        previous = Some(m.end());
    }
    // “债/次”及 N/C 开头的短词只交给字段、表格、代码配对和项目词典。
    static SHORT: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"(?:^|[\s:;,、。|“「(])(\p{Han}{2,4}(?:转债|优[0-9]{2})|\*?ST\p{Han}{2,4})")
    });
    for c in SHORT.captures_iter(text) {
        let m = c.get(1).unwrap();
        let right = &text[m.end()..];
        if valid_name(m.as_str())
            && (right.is_empty() || right.starts_with(|c: char| !c.is_alphanumeric()))
        {
            hits.push(Hit::new(m.range(), "security_name"));
        }
    }
}

pub(crate) fn cell(value: &str, col: Column) -> Option<&'static str> {
    match col {
        Column::Name => valid_name(value).then_some("security_name"),
        _ => (CODE.find(value).is_some_and(|m| m.as_str() == value)
            && valid_code(value, Some(col)))
        .then_some("security"),
    }
}

// “简称”不是专用字段，只有同行明确列出证券代码表头才补为证券简称列。
pub(crate) fn table_column(label: &str, has_code: bool) -> Option<Column> {
    if has_code && label.trim() == "简称" {
        Some(Column::Name)
    } else {
        column(label)
    }
}

pub(crate) fn code_header(label: &str) -> bool {
    matches!(column(label), Some(Column::Code | Column::HongKong))
}

fn tables(text: &str, hits: &mut Vec<Hit>) {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"[^ \t|\r\n]+"));
    let mut columns = vec![];
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let cells: Vec<_> = TOKEN.find_iter(line).collect();
        let has_code = cells.iter().any(|m| code_header(m.as_str()));
        let headers: Vec<_> = cells
            .iter()
            .map(|m| table_column(m.as_str(), has_code))
            .collect();
        if !cells.is_empty() && headers.iter().any(Option::is_some) {
            columns = headers;
        } else if !columns.is_empty() && cells.len() == columns.len() {
            let mut row = vec![];
            for (m, col) in cells.iter().zip(&columns) {
                if let Some(col) = col
                    && let Some(kind) = cell(m.as_str(), *col)
                {
                    row.push(Hit::new(offset + m.start()..offset + m.end(), kind));
                }
            }
            if row.is_empty() {
                columns.clear()
            }
            hits.extend(row);
        } else {
            columns.clear()
        }
        offset += line.len();
    }
}

pub(super) fn scan(text: &str, hits: &mut Vec<Hit>) {
    fields(text, hits);
    codes(text, hits);
    bonds(text, hits);
    if text.contains('\n')
        && (text.contains("代码") || text.contains("代号") || text.contains("简称"))
    {
        tables(text, hits)
    }
}
