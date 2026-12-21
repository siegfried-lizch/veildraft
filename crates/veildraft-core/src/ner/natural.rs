//! 仅给摘要生成候选，不参与 detect、自动登记或模型训练。
use super::{Detection, names, security};
use crate::model::{Form, Project, normalized};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

pub struct NaturalHint {
    pub original: String,
    pub full: String,
    pub form: Form,
    pub count: usize,
    pub piece: usize,
    pub start: usize,
}

static REGIONS: LazyLock<BTreeSet<&str>> = LazyLock::new(|| {
    include_str!("regions.txt")
        .lines()
        .flat_map(|s| s.split_whitespace().skip(1))
        .collect()
});
fn stems(full: &str) -> Vec<String> {
    let mut s = full;
    for _ in 0..2 {
        if let Some((n, _)) = s
            .char_indices()
            .take(8)
            .filter(|(n, _)| REGIONS.contains(&s[..*n]))
            .last()
        {
            s = &s[n..]
        } else {
            break;
        }
    }
    let mut result = vec![];
    for suffix in [
        "股份有限公司",
        "有限责任公司",
        "有限公司",
        "公司",
        "集团",
        "控股",
        "科技",
        "实业",
        "股份",
        "投资",
        "发展",
        "产业",
        "建设",
        "金融",
        "资本",
        "管理",
        "能源",
        "银行",
        "证券",
        "材料",
        "网络",
        "信息",
        "技术",
        "示例",
    ] {
        if let Some(v) = s.strip_suffix(suffix) {
            s = v;
            if (2..=4).contains(&s.chars().count()) && s.chars().all(|c| ('一'..='鿿').contains(&c))
            {
                result.push(s.into())
            }
        }
    }
    result
}
fn english(s: &str) -> bool {
    (2..=10).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_uppercase())
        && !matches!(
            s,
            "RMB"
                | "USD"
                | "CNY"
                | "HKD"
                | "CEO"
                | "CFO"
                | "IPO"
                | "ETF"
                | "ABS"
                | "EPS"
                | "ROE"
                | "EBITDA"
                | "GDP"
                | "ESG"
                | "N/A"
                | "ID"
        )
}
impl Project {
    pub fn natural_hints(&self, parts: &[(&str, &Detection)]) -> Vec<NaturalHint> {
        let mut links: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut protected = vec![];
        let mut known = self.retired_words();
        for (index, (text, d)) in parts.iter().enumerate() {
            for h in &d.hits {
                let full = &text[h.start..h.end];
                known.insert(normalized(full));
                if h.kind == "public" {
                    protected.push(full);
                    continue;
                }
                if !full.ends_with("公司")
                    || !matches!(h.kind, "org" | "project")
                    || names::public_alias(full)
                {
                    continue;
                }
                for term in stems(full) {
                    links.entry(term).or_default().insert(full.into());
                }
                let tail = &text[h.end..];
                if tail.trim().is_empty()
                    && let Some((cell, _)) = parts.get(index + 1)
                    && english(cell.trim())
                    && parts.iter().any(|(v, _)| {
                        matches!(v.trim(), "英文简称" | "英文缩写" | "English Short Name")
                    })
                {
                    links
                        .entry(cell.trim().into())
                        .or_default()
                        .insert(full.into());
                }
                if tail.starts_with(['|', '\t', ',', '，']) {
                    let term = tail
                        .trim_start_matches(['|', '\t', ',', '，', ' '])
                        .split(|c: char| !c.is_ascii_alphabetic())
                        .next()
                        .unwrap_or_default();
                    if english(term) {
                        links.entry(term.into()).or_default().insert(full.into());
                    }
                }
            }
        }
        let mut hints = vec![];
        for (word, companies) in links {
            if companies.len() != 1
                || known.contains(&normalized(&word))
                || self.rules().allowed(&word)
                || super::common_term(&word)
                || REGIONS.contains(word.as_str())
                || names::generic(&word)
                || (!english(&word) && names::public_alias(&word))
                || security::generic(&word)
                || matches!(
                    word.as_str(),
                    "PBOC" | "CSRC" | "SSE" | "SZSE" | "SAFE" | "MOF" | "SEC" | "HKEX" | "CBIRC"
                )
                || protected.iter().any(|s| s.contains(&word))
                || matches!(
                    word.as_str(),
                    "集团"
                        | "股份"
                        | "有限"
                        | "投资"
                        | "发展"
                        | "建设"
                        | "合伙"
                        | "企业"
                        | "控股"
                        | "资产"
                        | "管理"
                        | "项目"
                        | "科技"
                        | "产业"
                        | "中国"
                        | "证券"
                        | "银行"
                        | "信息"
                        | "资本"
                        | "金融"
                        | "发行"
                        | "股东"
                        | "董事会"
                        | "报告期"
                )
            {
                continue;
            }
            let mut count = 0;
            let mut first = None;
            let latin = english(&word);
            for (i, (text, d)) in parts.iter().enumerate() {
                for (start, _) in text.match_indices(&word) {
                    let end = start + word.len();
                    if d.hits.iter().any(|h| h.start < end && start < h.end) {
                        continue;
                    }
                    if latin
                        && (text[..start]
                            .chars()
                            .next_back()
                            .is_some_and(|c| c.is_ascii_alphanumeric())
                            || text[end..]
                                .chars()
                                .next()
                                .is_some_and(|c| c.is_ascii_alphanumeric()))
                    {
                        continue;
                    }
                    first.get_or_insert((i, start));
                    count += 1;
                }
            }
            if count >= 2
                && let Some((piece, start)) = first
                && let Some(full) = companies.into_iter().next()
            {
                hints.push(NaturalHint {
                    original: word,
                    full,
                    form: if latin {
                        Form::EnglishShort
                    } else {
                        Form::Short
                    },
                    count,
                    piece,
                    start,
                });
            }
        }
        hints
    }
}
