use super::*;
use crate::model::normalized;

struct Content {
    grams: BTreeSet<[char; 3]>,
    tags: BTreeSet<String>,
}
impl Content {
    fn from(text: &str) -> Self {
        let text = normalized(text).replace('【', "[").replace('】', "]");
        let chars: Vec<_> = text.chars().collect();
        let grams = chars.windows(3).map(|w| [w[0], w[1], w[2]]).collect();
        Self {
            grams,
            tags: document::labels(&text),
        }
    }
    fn score(&self, other: &Self) -> usize {
        let common = self.grams.intersection(&other.grams).count();
        (100 * common)
            .checked_div(self.grams.len() + other.grams.len() - common)
            .unwrap_or_default()
    }
}
#[derive(Serialize, PartialEq, Eq, Clone, Copy)]
pub enum Basis {
    ShortCodeAndContent,
    ShortCodeOnly,
    ContentSimilarity,
    LatestTextFallback,
}
pub struct Hit {
    pub index: usize,
    pub percent: usize,
    pub basis: Basis,
}
#[derive(Serialize, PartialEq, Eq)]
pub enum Resolution {
    UniqueHighConfidence,
    AmbiguousNeedPick,
    NoMatch,
}

#[derive(Deserialize, PartialEq, Eq)]
pub enum Direction {
    Mask,
    Restore,
}

pub fn detect_flow(
    mask_count: usize,
    restore_count: usize,
    only_pdf: bool,
    forced: Option<Direction>,
) -> &'static str {
    if only_pdf {
        return "UnsupportedOnly";
    }
    match forced {
        Some(Direction::Mask) => "Mask",
        Some(Direction::Restore) => "Restore",
        None if restore_count == 0 => "Mask",
        None if mask_count == 0 => "Restore",
        None => "Mixed",
    }
}

/// 每份回传件与该批最接近的一份比对。多文件按最弱一份判定，避免一份完全吻合掩盖混批。
pub fn locate(
    inputs: &[(Option<String>, String)],
    text: bool,
    batches: &[QuickBatchPayload],
) -> (Resolution, Vec<Hit>) {
    if inputs.is_empty() {
        return (Resolution::NoMatch, vec![]);
    }
    let codes: BTreeSet<_> = inputs.iter().filter_map(|(c, _)| c.as_ref()).collect();
    let queries: Vec<_> = inputs.iter().map(|(_, s)| Content::from(s)).collect();
    let mut hits = vec![];
    let mut exact_scaled = vec![];
    let mut by_code = vec![];
    let mut by_text = vec![];
    for (index, p) in batches.iter().enumerate() {
        let contents: Vec<_> = p.masked.iter().map(|s| Content::from(s)).collect();
        let code = codes.contains(&p.meta.short_code);
        let overlap = queries
            .iter()
            .all(|q| contents.iter().any(|c| !c.tags.is_disjoint(&q.tags)));
        // 纯缩放的短文本可能不足一个三元组，长合同又常有近乎相同的多个批次。
        // 所有输入须逐字命中同一批；同文多批、短码冲突仍沿用消歧规则。
        let exact =
            inputs.iter().all(|(_, text)| p.masked.contains(text)) && p.mode() == AmountMode::Scale;
        if exact {
            exact_scaled.push(index);
        }
        let percent = if exact {
            100
        } else {
            queries
                .iter()
                .map(|q| {
                    contents
                        .iter()
                        .map(|c| q.score(c))
                        .max()
                        .unwrap_or_default()
                })
                .min()
                .unwrap_or_default()
        };
        if code {
            by_code.push(index)
        }
        if text
            && p.meta.input_kind == InputKind::Text
            && overlap
            && queries
                .iter()
                .all(|q| contents.iter().any(|c| q.tags.is_subset(&c.tags)))
        {
            by_text.push(index)
        }
        if !code && !overlap && percent < 40 {
            continue;
        }
        let basis = match (code, percent >= 40) {
            (true, true) => Basis::ShortCodeAndContent,
            (true, false) => Basis::ShortCodeOnly,
            _ => Basis::ContentSimilarity,
        };
        hits.push(Hit {
            index,
            percent,
            basis,
        });
    }
    hits.sort_by_key(|h| std::cmp::Reverse(h.percent));
    let Some(best) = hits.first() else {
        return (Resolution::NoMatch, hits);
    };
    let lead = best.percent >= 65 && best.percent - hits.get(1).map_or(0, |h| h.percent) >= 15;
    let choice = if codes.len() > 1 {
        None
    } else if by_code.len() == 1
        && hits
            .iter()
            .any(|h| h.index == by_code[0] && h.percent >= 40)
    {
        Some(by_code[0])
    } else if codes.is_empty()
        && exact_scaled.len() == 1
        && hits.iter().filter(|h| h.percent == 100).count() == 1
    {
        Some(exact_scaled[0])
    } else if lead {
        Some(best.index)
    } else if by_text.len() == 1 {
        Some(by_text[0])
    } else {
        None
    };
    if let Some(pos) = hits.iter().position(|h| Some(h.index) == choice) {
        hits[..=pos].rotate_right(1);
        if text && !lead && !exact_scaled.contains(&hits[0].index) {
            hits[0].basis = Basis::LatestTextFallback
        }
        (Resolution::UniqueHighConfidence, hits)
    } else {
        (Resolution::AmbiguousNeedPick, hits)
    }
}
