//! L3 只绑定单一机构锚点。集合定义和说明性表格不生成别称。
use super::{Binding, Hit, pattern};
use crate::model::{Form, GlobalRules, normalized};
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock};

static DEFINITION: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r#"(?i)^[ \r\n]*\( *(?:(?:以(?:\r?\n)?下简称为?|英文简称?|股票简称|证券简称|下称|简称|英文名(?:称)?|hereinafter(?: +referred +to +as)?) *:? *"#,
        r#"([^()。]{1,180})|([“"「‘'][^()\r\n]{1,80}[”"」’'])) *\)"#
    ))
});
static ROW: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?m)^ *\|? *([^|\t\r\n]{1,100}?)(?: *[|\t] *([A-Za-z][A-Za-z0-9. &-]{1,40}))?(?: *\| *|[ \t]+|\r?\n *)?指(?: *\| *|[ \t]+)?(?:\r?\n *)?",
    )
});
static TERM: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?i)(?:^|[、;/,]|或)[ \r\n]*(?:英文名(?:称)?|简称)? *:? *(?:[“"「‘']([^”"」’']+)[”"」’']|([^“”"「」‘’'、;/,或]+))"#,
    )
});

fn bind(text: &str, full: &Hit, cell: regex::Match<'_>, offset: usize, out: &mut Vec<Binding>) {
    let value = cell.as_str();
    if ["合称", "统称", "共同称", "以下合称", "以下统称"]
        .iter()
        .any(|s| value.starts_with(s))
    {
        return;
    }
    for cap in TERM.captures_iter(value) {
        let item = cap.get(1).or_else(|| cap.get(2)).unwrap();
        let word = item.as_str().trim();
        let lead = text[offset..offset + cell.start()].trim_end_matches([' ', ':']);
        if (lead.ends_with("股票简称") || lead.ends_with("证券简称"))
            && super::security::generic(word)
        {
            continue;
        }
        if matches!(
            normalized(word).as_str(),
            "" | "下同"
                | "以下同"
                | "双方"
                | "各方"
                | "集团"
                | "本集团"
                | "本行"
                | "本所"
                | "委托人"
                | "受托人"
                | "出让方"
                | "受让方"
                | "托管行"
                | "审计机构"
                | "该行"
                | "本公司"
                | "公司或本公司"
                | "本公司或公司"
                | "发行人或公司"
                | "公司或发行人"
                | "子公司"
                | "母公司"
                | "该公司"
                | "本企业"
                | "受托管理人"
                | "债券受托管理人"
                | "担保方"
                | "担保人"
                | "被担保人"
                | "受信人"
                | "授信人"
                | "出借人"
                | "保证人"
                | "债权人"
                | "债务人"
                | "控股股东"
                | "实际控制人"
                | "借款人"
                | "贷款人"
                | "承租人"
                | "出租人"
                | "交易对方"
                | "主办券商"
                | "联席主承销商"
                | "承销商"
                | "保荐人"
        ) || word == &text[full.start..full.end]
            || word.contains(['[', ']', '\t', '。', '|', ':'])
            || word.matches('\n').count() > 1
            || word.starts_with("以下")
        {
            continue;
        }
        let start =
            offset + cell.start() + item.start() + item.len() - item.as_str().trim_start().len();
        if word.chars().all(|c| c.is_numeric() || c.is_whitespace())
            || word.contains("代码")
            || word.contains("编号")
        {
            continue;
        }
        let form = if GlobalRules::role(word) {
            Form::Role
        } else if word.is_ascii() && word.chars().any(|c| c.is_ascii_alphabetic()) {
            if word.chars().filter(|c| !c.is_whitespace()).count() <= 2 {
                Form::EnglishShort
            } else {
                Form::English
            }
        } else {
            Form::Short
        };
        out.push(Binding {
            full: full.start..full.end,
            alias: start..start + word.len(),
            form,
        });
    }
}

// 一层嵌套只接受紧邻全称的显式引号定义，两个名称分别回投到同一个全称。
pub(super) static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r#"^ *\( *(以下称|下文简称|以下简称|下称|简称) *(“[一-龥]{2,16}”|"[一-龥]{2,16}")"#,
        r#"(?: *\( *(?:简称|下称|又称) *(“[一-龥]{2,16}”|"[一-龥]{2,16}") *\))? *\)"#
    ))
});

pub(super) fn parse(text: &str, orgs: &[Hit]) -> Vec<Binding> {
    let mut out = vec![];
    let mut starts = BTreeMap::new();
    for org in orgs {
        starts.insert(org.start, org);
        let mut end = org.end;
        if let Some(c) = QUOTED.captures(&text[end..])
            && (c.get(3).is_some() || matches!(&c[1], "以下称" | "下文简称"))
        {
            for term in c.iter().skip(2).flatten() {
                let word = term.as_str().trim_matches(['“', '”', '"']);
                if org.kind == "public"
                    || super::names::private_alias(&text[org.start..org.end], word)
                {
                    bind(text, org, term, end, &mut out);
                }
            }
            end += c.get(0).unwrap().end();
        }
        while let Some(c) = DEFINITION.captures(&text[end..]) {
            bind(
                text,
                org,
                c.get(1).or_else(|| c.get(2)).unwrap(),
                end,
                &mut out,
            );
            end += c.get(0).unwrap().end();
        }
    }
    for row in ROW.captures_iter(text) {
        let Some(org) = starts.get(&row.get(0).unwrap().end()) else {
            continue;
        };
        let tail = text[org.end..].trim_start_matches(' ');
        let cell = row.get(1).unwrap().as_str();
        // “指”无列分隔时，仅接受同字号的紧排释义，避免把正文动词当成表头。
        let definition = row.get(0).unwrap().as_str();
        if definition == format!("{cell}指") && !text[org.start..org.end].starts_with(cell) {
            continue;
        }
        if cell.contains(['。', ':', ',']) || cell.ends_with('是') {
            continue;
        }
        if DEFINITION.is_match(tail)
            || tail.starts_with(",\n")
            || tail.is_empty()
            || tail.starts_with(['|', '\t', '\r', '\n', '。'])
        {
            bind(text, org, row.get(1).unwrap(), 0, &mut out);
            if let Some(english) = row.get(2) {
                bind(text, org, english, 0, &mut out);
            }
        }
    }
    static STOCK: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r#"(?:证券|股票|[AH] *股|港股)简称 *(?:为|是)? *: *[“"]?([\p{Han}A-Za-z]{3,10})(?:[”" ,;。)\r\n]|$)"#,
        )
    });
    for cell in STOCK.captures_iter(text) {
        let term = cell.get(1).unwrap();
        if super::security::generic(term.as_str()) {
            continue;
        }
        let mut owners = orgs
            .iter()
            .filter(|h| text[h.start..h.end].contains(term.as_str()));
        if let Some(owner) = owners.next()
            && owners.all(|h| text[h.start..h.end] == text[owner.start..owner.end])
        {
            bind(text, owner, term, 0, &mut out);
        }
    }
    out.sort_by_key(|b| b.alias.start);
    out
}
