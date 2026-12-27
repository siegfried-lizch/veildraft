//! 双模式只通过会话键访问计划。WebView 不提供标签、原文位置或权限。
use super::*;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRequest {
    scan_session_id: String,
    plan_version: u64,
    #[serde(flatten)]
    edit: Action,
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum Action {
    Toggle {
        original: String,
        selected: bool,
    },
    ToggleRegions {
        selected: bool,
    },
    AddTerm {
        original: String,
        kind: KindDto,
    },
    RenameFull {
        entity_id: String,
        original: Option<String>,
        kind: Option<KindDto>,
    },
    MergeEntities {
        source_entity_id: String,
        target_entity_id: String,
        target_form: crate::dto::FormDto,
    },
}
pub fn mask_plan_update(state: &AppState, r: PlanRequest) -> CmdResult<Value> {
    let id = r.scan_session_id.clone();
    {
        let mut scans = lock(&state.scans);
        if let Some(scan) = scans.get_mut(&id) {
            let v = scan.change(r)?;
            scan.staging = true;
            lock(&state.previews).remove(&id);
            return Ok(v);
        }
    }
    let mut store = lock(&state.quick);
    let s = store
        .scans
        .get_mut(&id)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    s.scan.change(r)
}
impl Scan {
    pub(super) fn apply_defaults(&self, opts: &mut Options) {
        for o in &self.plan.occurrences {
            if o.source == "region"
                && self.plan.selected(&o.word)
                && !opts.excluded_originals.contains(&o.word)
            {
                opts.included_regions.insert(o.word.clone());
            }
        }
    }
    pub(super) fn check_version(&self, version: Option<u64>) -> CmdResult<()> {
        if version.is_some_and(|v| v != self.plan.version()) {
            return Err(CommandError::new(Code::PlanStale)
                .detail("planVersion", self.plan.version().into()));
        }
        Ok(())
    }
    pub(super) fn allow(
        &mut self,
        tags: &[String],
        version: Option<u64>,
    ) -> CmdResult<BTreeSet<String>> {
        self.check_version(version)?;
        if tags.iter().any(|t| !self.offered.contains(t)) {
            return Err(CoreError::Invalid.into());
        }
        // Keep only tags across attempts. Resolve and validate the full set against
        // the current plan before recording any new decision.
        let words = public_words(self.plan.project(), self.releases.iter().chain(tags))?;
        self.releases.extend(tags.iter().cloned());
        Ok(words)
    }
    fn change(&mut self, r: PlanRequest) -> CmdResult<Value> {
        self.check_version(Some(r.plan_version))?;
        let edit = match r.edit {
            Action::Toggle { original, selected } => {
                if selected && self.plan.find(&original).is_none() {
                    let hint = self
                        .low_confidence_candidates
                        .get(&original)
                        .ok_or(CoreError::Invalid)?;
                    PlanEdit::ConfirmHint(original, hint.clone())
                } else {
                    PlanEdit::Toggle(original, selected)
                }
            }
            Action::ToggleRegions { selected } => PlanEdit::ToggleRegions(selected),
            Action::AddTerm { original, kind } => PlanEdit::AddTerm(original, kind.into()),
            Action::RenameFull {
                entity_id,
                original,
                kind,
            } => {
                let id = unhex(&entity_id)?;
                let e = self
                    .plan
                    .project()
                    .entities()
                    .iter()
                    .find(|e| e.active && e.id == id)
                    .ok_or(CoreError::Invalid)?;
                PlanEdit::RenameFull(
                    id,
                    original.unwrap_or_else(|| e.aliases[0].original.clone()),
                    kind.map_or(e.kind, Into::into),
                )
            }
            Action::MergeEntities {
                source_entity_id,
                target_entity_id,
                target_form,
            } => PlanEdit::Merge(
                unhex(&source_entity_id)?,
                unhex(&target_entity_id)?,
                target_form.into(),
            ),
        };
        let manual = match &edit {
            PlanEdit::ConfirmHint(word, _)
            | PlanEdit::AddTerm(word, _)
            | PlanEdit::RenameFull(_, word, _) => Some(word.clone()),
            _ => None,
        };
        if let Some(word) = &manual
            && !view::valid_term(word)
        {
            return Err(CoreError::Invalid.into());
        }
        let mut locations = Vec::new();
        if let Some(word) = &manual {
            let model = match &edit {
                PlanEdit::ConfirmHint(_, hint) if hint.source == "ModelFusion" => {
                    self.plan.model_context(word)
                }
                _ => None,
            };
            let hashes: BTreeMap<_, _> = self
                .files
                .iter()
                .map(|f| (&f.file_id, sha2_of(&f.data)))
                .collect();
            for ((id, location), text) in self.locations.iter().zip(&self.texts) {
                let Some(&file) = hashes.get(id) else {
                    continue;
                };
                let ranges = match &model {
                    Some(matches) => matches(text.text()),
                    None => veildraft_core::ner::matching_ranges(text.text(), word),
                };
                for range in ranges {
                    locations.push(document::Occurrence {
                        file,
                        word: text.text()[range.clone()].into(),
                        location: location.clone(),
                        source: if model.is_some() {
                            "ModelFusion"
                        } else {
                            "manual"
                        },
                        snippet: snippet(text.text(), range.start, range.end),
                    });
                }
            }
            if locations.is_empty() {
                return Err(CoreError::Invalid.into());
            }
        }
        let merged = match &edit {
            PlanEdit::RenameFull(id, word, _) => self
                .plan
                .find(word)
                .filter(|(e, _)| e.id != *id)
                .map(|(e, _)| json!({"entityId":hex(&e.id),"original":e.aliases[0].original})),
            _ => None,
        };
        self.plan.edit(r.plan_version, edit)?;
        if let Some(word) = manual {
            self.plan.locate_manual(&word, locations);
        }
        self.reset_review();
        self.refresh();
        let mut summary = self.summary();
        if let Some(target) = merged {
            summary["mergedInto"] = target;
        }
        Ok(summary)
    }
    pub(crate) fn reset_review(&mut self) {
        self.releases.clear();
        self.offered.clear();
    }
    pub(crate) fn refresh(&mut self) {
        self.terms.retain(|t| {
            self.plan.find(&t.original).is_some()
                || self.low_confidence_candidates.contains_key(&t.original)
        });
        let mut seen = BTreeSet::new();
        for o in &self.plan.occurrences {
            if !seen.insert(&o.word) {
                continue;
            }
            let Some((_, a)) = self.plan.find(&o.word) else {
                continue;
            };
            let t = view::Term {
                original: o.word.clone(),
                tag: self.plan.tag(&o.word),
                state: if self.plan.selected(&o.word) {
                    view::State::WillMask
                } else if !a.confirmed {
                    view::State::NeedsReview
                } else {
                    view::State::Excluded
                },
            };
            if let Some(old) = self.terms.iter_mut().find(|x| x.original == o.word) {
                *old = t
            } else {
                self.terms.push(t)
            }
        }
    }
    pub(super) fn summary(&self) -> Value {
        Self::describe(&self.plan, &self.files)
    }
    pub(super) fn describe(plan: &MaskPlan, inputs: &[ScanFile]) -> Value {
        let files: BTreeMap<_, _> = inputs.iter().map(|f| (sha2_of(&f.data), f)).collect();
        let mut occurrences = BTreeMap::<String, Vec<_>>::new();
        for o in &plan.occurrences {
            occurrences.entry(normalized(&o.word)).or_default().push(o);
        }
        let mut entities = vec![];
        for e in plan.project().entities().iter().filter(|e| e.active) {
            let mut terms = vec![];
            for a in &e.aliases {
                let Some(found) = occurrences.get(&normalized(&a.original)) else {
                    continue;
                };
                let mut samples = vec![];
                let mut tags = BTreeMap::new();
                for o in found.iter().take(3) {
                    let f = files.get(&o.file);
                    let tag = tags.entry(&o.word).or_insert_with(|| plan.tag(&o.word));
                    samples.push(json!({
                        "fileId": f.map(|f| &f.file_id), "fileName": f.map(|f| &f.name),
                        "location":o.location, "snippet":o.snippet, "source":o.source,
                        "original":o.word, "previewTag":tag
                    }));
                }
                terms.push(json!({
                    "original":a.original, "form":a.form, "previewTag":samples[0]["previewTag"],
                    "selected":plan.selected(&a.original), "confirmed":a.confirmed,
                    "occurrenceCount":found.len(),"mandatory":plan.project().rules().blocked(&a.original), "samples":samples
                }));
            }
            if !terms.is_empty() {
                entities.push(json!({"entityId":hex(&e.id),"kind":e.kind,"full":e.aliases[0].original,"terms":terms}));
            }
        }
        json!({"planVersion":plan.version(),"entities":entities})
    }
    pub(super) fn error(&mut self, e: CoreError) -> CommandError {
        let CoreError::Leaks(mut hits) = e else {
            return e.into();
        };
        if hits.iter().any(|h| h.candidate.is_none()) {
            hits.retain(|h| h.candidate.is_none());
            self.offered.extend(
                hits.iter()
                    .filter(|h| releasable(self.plan.project(), h))
                    .map(|h| h.tag.clone()),
            );
            return leak_error(self.plan.project(), self, &hits);
        }
        if let Err(err) = self.plan.review(&hits) {
            return err.into();
        }
        self.staging = true;
        self.refresh();
        CommandError::new(Code::Candidates)
            .detail("planVersion", self.plan.version().into())
            .detail("plan", self.summary())
    }
}
