//! 极速批次只继承外发记录，项目标签始终在目标项目内顺延分配。
use super::{QuickBatchPayload, hex};
use crate::{
    Error, Result,
    model::{Entity, Form, Kind, Project, normalized},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Action {
    KeepTargetMapping,
    RetireTargetAndUseIncoming,
    SkipIncomingEntity,
    KeepTargetAllowlist,
    RemoveFromProjectAllowlist,
    #[serde(other)]
    Invalid,
}
use Action::*;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    pub conflict_id: String,
    pub action: Action,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diff {
    pub original: String,
    pub kind: Kind,
    pub aliases: Vec<String>,
    pub target_tag: String,
    pub quick_tag: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub conflict_id: String,
    pub kind: &'static str,
    pub conflict_term: String,
    pub incoming_full: String,
    pub incoming_kind: Kind,
    pub incoming_aliases: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_entity_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_full: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_tag: Option<String>,
    pub allowed_actions: Vec<Action>,
    pub recommended_action: Action,
    pub reason: &'static str,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub reused_entity_count: usize,
    pub added_entity_count: usize,
    pub added_alias_count: usize,
    pub conflict_count: usize,
    pub short_alias_review_count: usize,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub default_recipient_note: String,
    pub summary: Counts,
    pub reused_items: Vec<Diff>,
    pub added_items: Vec<Diff>,
    pub conflicts: Vec<Conflict>,
}
fn terms(e: &Entity) -> Vec<String> {
    e.aliases
        .iter()
        .skip(1)
        .filter(|a| a.tag.is_some())
        .map(|a| a.original.clone())
        .collect()
}
fn incoming(p: &Project) -> impl Iterator<Item = &Entity> {
    p.entities().iter().filter(|e| e.active)
}
fn owners(p: &Project) -> BTreeMap<String, &Entity> {
    p.entities()
        .iter()
        .filter(|e| e.active)
        .flat_map(|e| {
            e.aliases
                .iter()
                .filter(|a| a.tag.is_some())
                .map(move |a| (normalized(&a.original), e))
        })
        .collect()
}
impl Project {
    pub fn preview_merge_quick_batch(&self, q: &QuickBatchPayload) -> Result<Preview> {
        q.validate()?;
        let source = q.project();
        if self
            .batches()
            .iter()
            .any(|b| b.id == source.batches()[0].id || hex(b.id) == q.meta.batch_id)
        {
            return Err(Error::conflict(crate::ConflictKind::Batch));
        }
        let mut plan = Preview {
            default_recipient_note: format!(
                "并自极速 #{} · {}",
                q.meta.short_code, q.display_title
            ),
            ..Default::default()
        };
        let existing = owners(self);
        let mut simulated = Self(self.0.clone());
        for e in incoming(&source) {
            let full = &e.aliases[0];
            let key = normalized(&full.original);
            let reuse = existing.get(&key).copied();
            let before = plan.conflicts.len();
            let mut added = 0;
            let mut short = 0;
            for a in e.aliases.iter().filter(|a| a.tag.is_some()) {
                let owner = existing.get(&normalized(&a.original)).copied();
                let mut conflict = |target: Option<&Entity>, actions: Vec<Action>, reason| {
                    plan.conflicts.push(Conflict {
                        conflict_id: format!("mc-{}", plan.conflicts.len()),
                        kind: if target.is_some() {
                            "AliasTargetConflict"
                        } else {
                            "AllowlistConflict"
                        },
                        conflict_term: a.original.clone(),
                        incoming_full: full.original.clone(),
                        incoming_kind: e.kind,
                        incoming_aliases: terms(e),
                        target_entity_id: target.map(|t| hex(t.id)),
                        target_full: target.map(|t| t.aliases[0].original.clone()),
                        target_tag: target.and_then(|t| t.aliases[0].tag.clone()),
                        recommended_action: actions[0],
                        allowed_actions: actions,
                        reason,
                    });
                };
                if self.rules().allowed(&a.original) {
                    conflict(
                        None,
                        vec![KeepTargetAllowlist, RemoveFromProjectAllowlist],
                        "该词在目标项目放行名单中",
                    );
                }
                if let Some(t) = owner {
                    if normalized(&t.aliases[0].original) != key {
                        let mut actions = vec![KeepTargetMapping];
                        if !t
                            .aliases
                            .iter()
                            .any(|a| self.rules().block.contains(&a.original))
                        {
                            actions.push(RetireTargetAndUseIncoming)
                        }
                        actions.push(SkipIncomingEntity);
                        conflict(Some(t), actions, "该词已归属其他项目词条");
                    }
                } else if a.form != Form::Full {
                    added += 1;
                    short += usize::from(
                        matches!(a.form, Form::Short | Form::EnglishShort)
                            && normalized(&a.original).chars().count() <= 2,
                    );
                }
            }
            if plan.conflicts.len() != before {
                continue;
            }
            let target = if let Some(t) = reuse {
                t
            } else {
                simulated.add(e.kind, full.original.clone(), vec![])?;
                simulated.entities().last().ok_or(Error::Invalid)?
            };
            let diff = Diff {
                original: full.original.clone(),
                kind: e.kind,
                aliases: terms(e),
                target_tag: target.aliases[0].tag.clone().ok_or(Error::Invalid)?,
                quick_tag: full.tag.clone(),
            };
            if reuse.is_some() {
                plan.reused_items.push(diff)
            } else {
                plan.added_items.push(diff)
            }
            plan.summary.added_alias_count += added;
            plan.summary.short_alias_review_count += short;
        }
        plan.summary.conflict_count = plan.conflicts.len();
        plan.summary.reused_entity_count = plan.reused_items.len();
        plan.summary.added_entity_count = plan.added_items.len();
        Ok(plan)
    }
    pub fn apply_merge_quick_batch(
        &mut self,
        q: &QuickBatchPayload,
        choices: &[Resolution],
        note: Option<String>,
    ) -> Result<Counts> {
        let plan = self.preview_merge_quick_batch(q)?;
        let selected: BTreeMap<_, _> = choices.iter().map(|r| (&r.conflict_id, r.action)).collect();
        if selected.len() != choices.len()
            || selected.len() != plan.conflicts.len()
            || plan.conflicts.iter().any(|c| {
                !selected
                    .get(&c.conflict_id)
                    .is_some_and(|a| c.allowed_actions.contains(a))
            })
        {
            return Err(Error::Unresolved);
        }
        let mut next = Self(self.0.clone());
        let mut skip = BTreeSet::new();
        let mut omit = BTreeSet::new();
        let mut retire = BTreeSet::new();
        let mut allow = self.rules().allow.clone();
        for c in &plan.conflicts {
            let action = selected[&c.conflict_id];
            if action == SkipIncomingEntity
                || matches!(action, KeepTargetMapping | KeepTargetAllowlist)
                    && c.incoming_full == c.conflict_term
            {
                skip.insert(&c.incoming_full);
            }
        }
        let existing = owners(self);
        for c in &plan.conflicts {
            if skip.contains(&c.incoming_full) {
                continue;
            }
            let key = normalized(&c.conflict_term);
            match selected[&c.conflict_id] {
                KeepTargetMapping | KeepTargetAllowlist => {
                    omit.insert(key);
                }
                RemoveFromProjectAllowlist => allow.retain(|w| normalized(w) != key),
                RetireTargetAndUseIncoming => {
                    retire.insert(
                        existing
                            .get(&key)
                            .ok_or(Error::conflict(crate::ConflictKind::Alias))?
                            .id,
                    );
                }
                _ => return Err(Error::Unresolved),
            }
        }
        if allow != self.rules().allow {
            next.batch_allow(allow);
            next.record(crate::model::Operation::RulesUpdated);
        }
        for id in retire {
            if omit
                .iter()
                .any(|k| existing.get(k).is_some_and(|t| t.id == id))
            {
                return Err(Error::Unresolved);
            }
            next.retire(id)?;
        }
        let source = q.project();
        let mut counts = Counts {
            conflict_count: plan.conflicts.len(),
            ..Default::default()
        };
        let active: BTreeMap<_, _> = owners(&next).into_iter().map(|(k, e)| (k, e.id)).collect();
        // 先分配预检已展示的代号，后处理依赖冲突选择的新增词。
        let pending: BTreeSet<_> = plan.conflicts.iter().map(|c| &c.incoming_full).collect();
        let mut ordered: Vec<_> = incoming(&source).collect();
        ordered.sort_by_key(|e| pending.contains(&e.aliases[0].original));
        for e in ordered {
            let full = &e.aliases[0].original;
            if skip.contains(full) {
                continue;
            }
            let aliases: Vec<_> = e
                .aliases
                .iter()
                .skip(1)
                .filter(|a| {
                    a.tag.is_some()
                        && !omit.contains(&normalized(&a.original))
                        && !active.contains_key(&normalized(&a.original))
                })
                .map(|a| (a.form, a.original.clone()))
                .collect();
            counts.added_alias_count += aliases.len();
            if let Some(id) = active.get(&normalized(full)) {
                if !aliases.is_empty() {
                    next.add_aliases(*id, aliases)?
                }
                counts.reused_entity_count += 1;
            } else {
                next.add(e.kind, full.clone(), aliases)?;
                counts.added_entity_count += 1;
            }
        }
        let mut batch = source.batches()[0].clone();
        batch.recipient_note = note.unwrap_or(plan.default_recipient_note);
        batch.legacy_tags = source.restore_tags();
        batch.legacy_short_code = Some(q.meta.short_code.clone());
        next.inherit_batch(batch, &source)?;
        *self = next;
        Ok(counts)
    }
}
