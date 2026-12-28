//! 冻结的六类过滤和单锚点冲突备选。均不产生自动替换。
use super::*;
use regex::Regex;
use std::sync::LazyLock;

static TERMS: LazyLock<std::collections::BTreeSet<&str>> = LazyLock::new(|| {
    include_str!("non_person.txt")
        .split_whitespace()
        .chain("经办人 负责人 复核人 联系人 贵方 我方 双方 合成 签收 签发人".split_whitespace())
        .collect()
});
static STATUS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:待|尚待|暂未|未)(?:定|指定|确定|填写|填|确认|安排|补充|提供|披露)|暂缺|暂无|(?:待|暂未|尚未|未|另行)(?:核实|明确|落实|选定|公布|签字|签署|到岗|填报|补录|委派|任命)|哈希值|校验码|散列值|不适用|空缺|未定人选)$").unwrap()
});
const ROLES: &str = "本公司 该公司 公司 本集团 集团 本行 该行 银行 发行人 甲方 乙方 丙方 担保方 担保人 主承销商 承销商 债权人 债务人 交易对方 合作银行 国投公司 董事长 董事 监事 总经理 律师 会计师 本所 本次交易 股东";

fn person(word: &str, right: &str, score: f32, extend: bool) -> bool {
    static WRAP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[一-龥]\n[一-龥]{1,2}$").unwrap());
    static TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[一-龥]{2}\n[一-龥]$").unwrap());
    static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\S[ 　]+\S{1,2}$").unwrap());
    let s: String = word.split_whitespace().collect();
    if !(2..=10).contains(&s.chars().count())
        || !s.chars().all(|c| matches!(c, '㐀'..='鿿' | '·'))
        || STATUS.is_match(&s)
        || TERMS.contains(s.as_str())
        || veildraft_core::ner::ambiguous_field(&s)
        || s.contains('某')
        || s.starts_with([
            '各', '该', '本', '其', '由', '被', '将', '及', '与', '在', '对', '为', '因', '请',
            '等',
        ])
        || s.ends_with(['的', '与', '及', '等'])
    {
        return false;
    }
    if s != word
        && !(SPACE.is_match(word) && (s.chars().count() == 2 || score >= 0.60)
            || score >= 0.90 && (WRAP.is_match(word) || extend && TAIL.is_match(word)))
    {
        return false;
    }
    ![
        ('经', '理'),
        ('律', '师'),
        ('主', '任'),
        ('董', '事'),
        ('组', '长'),
    ]
    .iter()
    .any(|&(a, b)| s.ends_with(a) && right.starts_with(b))
}

fn keep(text: &str, p: &Prediction, variant: Variant, extend: bool) -> bool {
    let w = &text[p.range.clone()];
    let n = w.chars().count();
    let floors = match variant {
        Variant::Lite => [0.70, 0.30, 0.50, 0.98, 0.50, 0.70],
        Variant::Large => [0.60, 0.94, 0.25, 0.98, 0.70, 0.80],
    };
    let Some(i) = LABELS.iter().position(|&k| k == p.label) else {
        return false;
    };
    if n < 2 || p.score < floors[i] {
        return false;
    }
    if p.label == "person" {
        return person(w, &text[p.range.end..], p.score, extend);
    }
    if w.contains('\n')
        || [
            "各",
            "有关",
            "相关",
            "当地",
            "本级",
            "同级",
            "上级",
            "下级",
            "主管",
            "本公司",
            "该",
        ]
        .iter()
        .any(|s| w.starts_with(s))
    {
        return false;
    }
    match p.label {
        "org" => {
            n >= 4
                && !TERMS.contains(w)
                && !matches!(
                    w,
                    "股份公司"
                        | "投资公司"
                        | "集团公司"
                        | "商业银行"
                        | "会计师事务所"
                        | "律师事务所"
                )
        }
        "address" => n >= 4 && !w.ends_with(['省', '市', '县']) && !w.ends_with("自治区"),
        "public" => n >= 3,
        "alias" => !ROLES
            .split_whitespace()
            .any(|s| w.split_whitespace().flat_map(str::chars).eq(s.chars())),
        _ => true,
    }
}

fn boundary(text: &str, p: &Prediction, h: &Hit) -> bool {
    static PUBLIC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:同志任.{0,5})?市.{1,10}(?:局|委|政府)$").unwrap());
    static END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:为|对.|全面)$").unwrap());
    let (a, b, x, y) = (p.range.start, p.range.end, h.start, h.end);
    match h.kind {
        "public" => a == x && b < y && PUBLIC.is_match(&text[b..y]),
        "person" if b == y => text.get(x..a) == Some("为") || x == a + 3,
        "person" if a == x => {
            y > b && END.is_match(&text[b..y]) || b > y && text[y..b].starts_with('\n')
        }
        _ => false,
    }
}

pub(super) fn review(
    text: &str,
    anchors: &[Hit],
    mut predictions: Vec<Prediction>,
    variant: Variant,
) -> Result<Vec<ReviewHint>> {
    if predictions
        .iter()
        .any(|p| text.get(p.range.clone()).is_none() || !p.score.is_finite())
        || anchors.iter().any(|a| text.get(a.start..a.end).is_none())
    {
        return Err(Error::Invalid);
    }
    predictions.sort_by(|p, q| {
        q.score.total_cmp(&p.score).then_with(|| {
            (p.range.start, p.range.end, p.label).cmp(&(q.range.start, q.range.end, q.label))
        })
    });
    let mut occupied = vec![false; text.len()];
    for h in anchors {
        occupied[h.start..h.end].fill(true);
    }
    let mut used = vec![false; text.len()];
    let mut out = vec![];
    for conflict in [false, true] {
        for p in &predictions {
            let r = p.range.clone();
            if used[r.clone()].contains(&true) || occupied[r.clone()].contains(&true) != conflict {
                continue;
            }
            let mut extend = false;
            if conflict {
                if p.label != "person" || p.score < 0.90 {
                    continue;
                }
                let mut hits = anchors
                    .iter()
                    .filter(|h| h.start < r.end && r.start < h.end);
                let Some(h) = hits.next() else { continue };
                if hits.next().is_some()
                    || used[h.start..h.end].contains(&true)
                    || !boundary(text, p, h)
                {
                    continue;
                }
                extend = h.kind == "person" && h.end == r.start + 6;
            }
            if !keep(text, p, variant, extend) {
                continue;
            }
            used[r.clone()].fill(true);
            out.push(ReviewHint {
                hit: Hit {
                    start: r.start,
                    end: r.end,
                    kind: p.label,
                    review: true,
                },
                conflict,
            });
        }
    }
    out.sort_by_key(|h| h.hit.start);
    Ok(out)
}
