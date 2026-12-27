//! 在副本上按全文首次出现顺序登记。同一全称的所有定义一次交给实体模型分配标签。
use super::Detection;
use crate::{
    Error, Result,
    model::{Form, Kind, Project, normalized},
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn entity_kind(kind: &str, word: &str) -> Kind {
    match kind {
        "org" if word.ends_with("公司") || super::names::regional_company(word) => Kind::Company,
        "org" => Kind::Organization,
        "person" => Kind::Person,
        "address" => Kind::Address,
        "sensitive" => Kind::Sensitive,
        _ => Kind::Identifier,
    }
}

impl Project {
    /// 接受本文的规则识别结果。短简称只登记为未确认，冲突不写入任何实体。
    pub fn register_detected(&mut self, input: &str) -> Result<()> {
        let mut next = Self(self.0.clone());
        next.register(input, next.detect(input))?;
        *self = next;
        Ok(())
    }

    pub(crate) fn register(&mut self, input: &str, detection: Detection) -> Result<()> {
        let mut plan = crate::document::MaskPlan::new(self)?;
        let mut detection = detection;
        detection
            .hits
            .retain(|h| !matches!(h.kind, "public" | "region"));
        plan.include(
            [0; 32],
            &[crate::document::Fragment {
                location: "正文".into(),
                text: input.into(),
                candidates: detection,
                amounts: vec![],
            }],
        )?;
        *self = plan.project().clone();
        Ok(())
    }

    pub(crate) fn register_selected(
        &mut self,
        input: &str,
        detection: Detection,
        included_public: &BTreeSet<String>,
        included_regions: &BTreeSet<String>,
    ) -> Result<()> {
        let mut groups: BTreeMap<String, Vec<(Form, String)>> = BTreeMap::new();
        for b in detection.bindings {
            let full = normalized(&input[b.full]);
            let alias = &input[b.alias];
            let key = normalized(alias);
            if key == full {
                continue;
            }
            let group = groups.entry(full).or_default();
            if !group.iter().any(|(_, a)| normalized(a) == key) {
                group.push((b.form, alias.replace(['\r', '\n', '\t'], "")));
            }
        }
        let mut known = BTreeMap::new();
        for e in self.entities().iter().filter(|e| e.active) {
            for a in &e.aliases {
                if a.tag.is_some() {
                    known.insert(normalized(&a.original), (e.id, a.form));
                }
            }
        }
        let mut visited = BTreeSet::new();
        for hit in detection.hits {
            if hit.kind == "alias" {
                continue;
            }
            let word = &input[hit.start..hit.end];
            let key = normalized(word);
            if (hit.kind == "public" && !included_public.contains(&key))
                || (hit.kind == "region" && !included_regions.contains(&key))
            {
                continue;
            }
            if !visited.insert(key.clone()) {
                continue;
            }
            let mut aliases = groups.remove(&key).unwrap_or_default();
            for (form, alias) in &aliases {
                if *form != Form::Role
                    && let Some(&(owner, _)) = known.get(&normalized(alias))
                    && known.get(&key).is_none_or(|(id, _)| *id != owner)
                {
                    let existing = self
                        .entities()
                        .iter()
                        .find(|e| e.id == owner)
                        .ok_or(Error::Invalid)?;
                    return Err(crate::fault::ambiguous(
                        alias,
                        &existing.aliases[0].original,
                        word,
                    ));
                }
            }
            if let Some(&(id, form)) = known.get(&key) {
                if aliases.is_empty() {
                    continue;
                }
                if form != Form::Full {
                    return Err(Error::conflict(crate::ConflictKind::Alias));
                }
                let entity = self
                    .entities()
                    .iter()
                    .find(|e| e.id == id)
                    .ok_or(Error::Invalid)?;
                aliases.retain(|(_, a)| {
                    !entity
                        .aliases
                        .iter()
                        .any(|old| normalized(&old.original) == normalized(a))
                });
                if !aliases.is_empty() {
                    self.add_aliases(id, aliases)?;
                }
            } else if hit.kind == "public" {
                self.activate_optional(Kind::Organization, &word.replace(['\r', '\n', '\t'], ""))?;
            } else if hit.kind == "region" {
                self.activate_optional(Kind::Region, word)?;
            } else {
                let spelling = word.replace(['\r', '\n', '\t'], "");
                let id = self.add(entity_kind(hit.kind, &spelling), spelling, aliases)?;
                for a in &self.entities().last().ok_or(Error::Invalid)?.aliases {
                    if a.tag.is_some() {
                        known.insert(normalized(&a.original), (id, a.form));
                    }
                }
            }
        }
        // 全称被另一跨度覆盖或与旧简称重名，禁止把定义指向其他实体。
        if !groups.is_empty() {
            return Err(Error::conflict(crate::ConflictKind::Alias));
        }
        Ok(())
    }
}
