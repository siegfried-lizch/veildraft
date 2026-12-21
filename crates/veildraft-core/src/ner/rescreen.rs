//! 同批全称与本次推理共享左切护栏。只允许删去能完整解释为修饰语的前缀。
use super::*;

fn safe_modifier(prefix: &str) -> bool {
    // 用完整短语的正向证据，不能凭“未查到地名/行业词”裁掉未知字号。
    static MODIFIER: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            "^(?:整合|评价|鉴定|赔偿|补偿|清偿|投资|同时|关联方|出资方|律师|此外|",
            "经营主体是|评级结果|受托管理人|(?:近期|近日|随后|其后|先行|后续|持续|积极|进一步|共同|联合|直接|间接|",
            "分别|陆续|多次|正式|成功|计划|拟议|拟|将|已|仍|曾|正|再次|再|并|还|重点|主要|本次|本期)*",
            "(?:洽谈|接洽|磋商|协商|拟订|参与|推动|完成|签约|洽购|并购|引进|引入|纳入|",
            "承接|接手|接收|接管|参股|入股|增持|减持|收购|拜访|走访|考察|",
            "调研|对接|联络|约见|会见|走进|选定|选取|聘用|聘请|包括|涉及|涵盖|来自|持有|持有的|",
            "提及|列示|列入|并表|归属|隶属|隶属于|转至|转给|转入|委派|赴|至)+)$"
        ))
    });
    MODIFIER.is_match(prefix) && !region::inside_place(prefix, 0)
}

impl Detection {
    fn shrink(
        &mut self,
        text: &str,
        same_batch: bool,
        mut supported: impl FnMut(usize, usize) -> bool,
    ) {
        for h in &mut self.hits {
            if h.kind != "org" || !self.rule_orgs.contains(&(h.start, h.end)) {
                continue;
            }
            let Some(raw) = text.get(h.start..h.end) else {
                continue;
            };
            // 最早的合法切点优先。原文偏移同时更新全称定义。
            for (i, _) in raw.char_indices().skip(1).take(12) {
                let start = h.start + i;
                // 单字兼作字号，只接受同批独立全称佐证，表单原值优先。
                let short_lead = same_batch
                    && matches!(&raw[..i], "受" | "被" | "现" | "指" | "除" | "聘" | "以")
                    && !text[..h.start]
                        .trim_end_matches(' ')
                        .ends_with([':', '：', '\t', '|'])
                    && !region::inside_place(raw, 0);
                if (safe_modifier(&raw[..i]) || short_lead)
                    && supported(start, h.end)
                    && names::complete_org(&normalized(&raw[i..]))
                {
                    for b in &mut self.bindings {
                        if b.full == (h.start..h.end) {
                            b.full.start = start;
                        }
                    }
                    h.start = start;
                    break;
                }
            }
        }
    }
}

/// 只采纳各片段原先独立命中的机构。先做快照，避免按文件顺序级联推断。
pub fn refine_batch(parts: &mut [(&str, &mut Detection)]) {
    let mut known = BTreeSet::new();
    for (text, d) in parts.iter() {
        for h in &d.hits {
            if h.kind == "org"
                && let Some(full) = text.get(h.start..h.end)
            {
                known.insert(normalized(full));
            }
        }
    }
    if known.len() > 1 {
        for (text, d) in parts {
            d.shrink(text, true, |a, b| known.contains(&normalized(&text[a..b])));
        }
    }
}

/// 同一批按词聚合，表单、称谓、明确名单和模型人名信号优先于弱证据。
pub fn prefer_strong_people(parts: &mut [(&str, &mut Detection)]) {
    let mut strong = BTreeSet::new();
    for (text, d) in parts.iter() {
        for h in &d.hits {
            if h.kind == "person" && !h.review {
                strong.insert(normalized(&text[h.start..h.end]));
            }
        }
    }
    for (text, d) in parts {
        for h in &mut d.hits {
            if h.kind == "person"
                && h.review
                && d.weak_people.contains(&(h.start, h.end))
                && strong.contains(&normalized(&text[h.start..h.end]))
            {
                h.review = false;
            }
        }
    }
}

impl Project {
    /// 复用当前文本的原始预测。先验证并取得已有提示，再调整规则，失败时不写回部分结果。
    pub fn rescreen(
        &self,
        text: &str,
        d: &mut Detection,
        model: &dyn EntityModel,
        predictions: Vec<Prediction>,
    ) -> Result<Vec<ReviewHint>> {
        let mut right = BTreeSet::new();
        let mut people = vec![];
        if d.hits.iter().any(|h| text.get(h.start..h.end).is_none()) {
            return Err(Error::Invalid);
        }
        for p in &predictions {
            let r = &p.range;
            if !p.score.is_finite() || text.get(r.clone()).is_none_or(|s| s.trim().is_empty()) {
                return Err(Error::Invalid);
            }
            match p.label {
                "org" if p.score >= 0.85 => {
                    right.insert((r.start, r.end));
                }
                "person" => people.push(r.clone()),
                _ => {}
            }
        }
        let hints = self.model_hints(text, d, model, predictions)?;
        people.sort_by_key(|r| r.start);
        let mut person_index = 0;
        let mut person_end = 0;
        if !right.is_empty() {
            let retired = self.retired_words();
            d.shrink(text, false, |a, b| {
                right.contains(&(a, b))
                    && !self.rules().allowed(&text[a..b])
                    && !retired.contains(&normalized(&text[a..b]))
            });
        }
        for h in &mut d.hits {
            if h.kind != "person" || !d.weak_people.contains(&(h.start, h.end)) {
                continue;
            }
            // 规则按起点有序。保留所有分数的人名信号，含相互覆盖的窗口预测。
            while let Some(r) = people.get(person_index)
                && r.start < h.end
            {
                person_end = person_end.max(r.end);
                person_index += 1;
            }
            h.review = person_end <= h.start;
        }
        Ok(hints)
    }
}
