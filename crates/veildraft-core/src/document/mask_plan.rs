//! 一次扫描冻结归属、标签和出现位置。编辑只作用于工作副本，提交以基线指纹为准。
use super::*;
use crate::model::{Entity, Form, Kind};

#[derive(Clone)]
pub struct Occurrence {
    pub file: Fingerprint,
    pub location: String,
    pub word: String,
    pub source: &'static str,
    pub snippet: String,
}
#[derive(Clone)]
pub struct MaskPlan {
    pub(super) model_sites: BTreeMap<String, Vec<ModelSite>>,
    owners: BTreeMap<String, (usize, usize)>,
    base: Fingerprint,
    project: Project,
    files: BTreeSet<Fingerprint>,
    pub occurrences: Vec<Occurrence>,
    alternatives: BTreeMap<String, String>,
    region_default: bool,
    // 仅当前扫描的低置信规则人名。沿用显式取消的导出、复查与提交路径。
    pending_people: BTreeSet<String>,
    choices: BTreeMap<String, bool>,
    version: u64,
}
pub enum PlanEdit {
    Toggle(String, bool),
    RenameFull(Id, String, Kind),
    AddTerm(String, Kind),
    ConfirmHint(String, LowConfidenceMeta),
    Merge(Id, Id, Form),
    ToggleRegions(bool),
}
fn same_subject(a: &str, b: &str) -> bool {
    let core = |s: &str| {
        let mut s = normalized(s);
        for tail in ["股份有限公司", "有限责任公司", "有限公司", "公司"] {
            if let Some(x) = s.strip_suffix(tail) {
                s = x.to_owned();
                break;
            }
        }
        s
    };
    let (a, b) = (core(a), core(b));
    if a.chars().count().min(b.chars().count()) < 4 {
        return false;
    }
    if a.ends_with(&b) || b.ends_with(&a) {
        return true;
    }
    let without_city = |s: &str| s.replace(['省', '市', '区', '县'], "");
    if without_city(&a) == without_city(&b) {
        return true;
    }
    let stem = |s: &str| {
        s.rsplit(['市', '省', '区', '县'])
            .next()
            .unwrap_or(s)
            .to_owned()
    };
    stem(&a) == stem(&b) && stem(&a).chars().count() >= 4
}
impl MaskPlan {
    pub fn new(p: &Project) -> Result<Self> {
        Ok(Self {
            model_sites: Default::default(),
            owners: Self::index(p),
            base: p.document_state()?,
            project: p.clone(),
            files: Default::default(),
            occurrences: vec![],
            alternatives: Default::default(),
            region_default: false,
            pending_people: Default::default(),
            choices: Default::default(),
            version: 1,
        })
    }
    // 兼容旧版连续导出。不能用已经裁掉未选实体的持久化快照替换完整扫描计划。
    pub fn can_rebase(&self, base: &Project) -> bool {
        self.project
            .entities()
            .iter()
            .filter(|e| e.active)
            .all(|e| {
                base.entities().iter().any(|other| {
                    other.id == e.id
                        && (!e.batch_public || other.active)
                        && other.aliases.len() >= e.aliases.len()
                })
            })
    }
    pub fn rebase(&mut self, base: &Project) -> Result<()> {
        if !self.can_rebase(base) {
            return Err(Error::Stale);
        }
        self.base = base.document_state()?;
        self.project = base.clone();
        self.choices.clear();
        self.reserve_spellings();
        self.version += 1;
        Ok(())
    }
    pub fn mutate<T>(&mut self, f: impl FnOnce(&mut Project) -> Result<T>) -> Result<T> {
        let mut next = self.project.clone();
        let result = f(&mut next)?;
        next.validate()?;
        self.project = next;
        self.reserve_spellings();
        self.version += 1;
        Ok(result)
    }
    pub fn review(&mut self, leaks: &[Leak]) -> Result<()> {
        let mut work = self.clone();
        for l in leaks {
            if let Some(kind) = l.candidate {
                work.occurrences.push(Occurrence {
                    file: l.file,
                    location: l.part.clone(),
                    word: l.original.clone(),
                    source: "review",
                    snippet: l.snippet.clone(),
                });
                work.apply(PlanEdit::AddTerm(l.original.clone(), kind))?;
            }
        }
        work.version += 1;
        *self = work;
        Ok(())
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn default_regions(&mut self, selected: bool) {
        self.region_default = selected;
    }
    pub fn visible(&self, key: &str) -> bool {
        self.occurrences.iter().any(|o| normalized(&o.word) == key)
    }
    fn index(project: &Project) -> BTreeMap<String, (usize, usize)> {
        let mut result = BTreeMap::new();
        for (i, e) in project
            .entities()
            .iter()
            .enumerate()
            .filter(|(_, e)| e.active)
        {
            for (j, a) in e
                .aliases
                .iter()
                .enumerate()
                .filter(|(_, a)| a.tag.is_some())
            {
                result.insert(normalized(&a.original), (i, j));
            }
        }
        result
    }
    pub fn find(&self, word: &str) -> Option<(&Entity, &crate::model::Alias)> {
        let &(i, j) = self.owners.get(&normalized(word))?;
        let e = &self.project.entities()[i];
        Some((e, &e.aliases[j]))
    }
    pub fn tag(&self, word: &str) -> Option<String> {
        let (_, a) = self.find(word)?;
        let t = a.tag.as_ref()?;
        if word != a.original
            && let Some(index) = self
                .project
                .0
                .spellings
                .get(t)
                .and_then(|v| v.iter().position(|s| s == word))
        {
            return Some(crate::text::variant_tag(t, index + 1));
        }
        Some(self.alternatives.get(t).unwrap_or(t).clone())
    }
    /// 地区上下文按实际可替换位置取样，不展示完整公司、保留机构或证券内的子串。
    pub fn region_context(&self, word: &str) -> Option<impl Fn(&str) -> Vec<Range<usize>>> {
        let (e, _) = self.find(word)?;
        if e.kind != Kind::Region {
            return None;
        }
        let index = crate::ner::DetectionIndex::new(&self.project);
        let key = normalized(word);
        Some(move |text: &str| {
            index
                .registered_hits(text)
                .into_iter()
                .filter(|h| h.kind == "region" && normalized(&text[h.start..h.end]) == key)
                .map(|h| h.start..h.end)
                .collect()
        })
    }
    pub fn selected(&self, word: &str) -> bool {
        self.choices
            .get(&normalized(word))
            .copied()
            .unwrap_or_else(|| {
                !self.pending_people.contains(&normalized(word))
                    && self.find(word).is_some_and(|(e, a)| {
                        self.project.rules().blocked(word)
                            || if e.kind == Kind::Region {
                                self.region_default
                            } else {
                                !e.batch_public && a.confirmed
                            }
                    })
            })
    }
    pub fn include(&mut self, file: Fingerprint, fragments: &[Fragment]) -> Result<()> {
        let mut work = self.clone();
        if !work.files.insert(file) {
            return Err(Error::conflict(crate::ConflictKind::DuplicateFile));
        }
        let mut definitions = BTreeMap::<String, String>::new();
        let mut variants = BTreeMap::new();
        let mut public = BTreeSet::new();
        let mut regions = BTreeSet::new();
        for f in fragments {
            for h in &f.candidates.hits {
                let word = &f.text[h.start..h.end];
                match h.kind {
                    "person" if h.review && !self.project.rules().blocked(word) => {
                        work.pending_people.insert(normalized(word));
                    }
                    "public" => {
                        public.insert(normalized(word));
                    }
                    "region" => {
                        regions.insert(normalized(word));
                    }
                    _ => {}
                }
                let before = f.text[..h.start]
                    .char_indices()
                    .rev()
                    .nth(23)
                    .map_or(0, |(i, _)| i);
                let after = f.text[h.end..]
                    .char_indices()
                    .nth(24)
                    .map_or(f.text.len(), |(i, _)| h.end + i);
                work.occurrences.push(Occurrence {
                    file,
                    location: f.location.clone(),
                    word: word.to_owned(),
                    source: h.kind,
                    snippet: f.text[before..after].into(),
                });
            }
            for b in &f.candidates.bindings {
                if b.form == Form::Role {
                    continue;
                }
                let full = &f.text[b.full.clone()];
                let alias = &f.text[b.alias.clone()];
                let first = definitions
                    .entry(normalized(alias))
                    .or_insert_with(|| full.into());
                if normalized(first) != normalized(full) {
                    if !same_subject(first, full) {
                        return Err(crate::fault::ambiguous(alias, first, full));
                    }
                    variants.insert(normalized(full), (full.to_owned(), first.clone()));
                }
            }
        }
        for f in fragments {
            if f.candidates.hits.is_empty() && f.candidates.bindings.is_empty() {
                continue;
            }
            let mut d = f.candidates.clone();
            d.hits
                .retain(|h| !variants.contains_key(&normalized(&f.text[h.start..h.end])));
            d.bindings
                .retain(|b| !variants.contains_key(&normalized(&f.text[b.full.clone()])));
            work.project
                .register_selected(&f.text, d, &public, &regions)?;
        }
        work.owners = Self::index(&work.project);
        for (_, (variant, first)) in variants {
            let (e, _) = work.find(&first).ok_or(Error::Invalid)?;
            let id = e.id;
            if let Some((other, _)) = work.find(&variant) {
                if other.id != id {
                    return Err(crate::fault::ambiguous(&variant, &first, &variant));
                }
            } else {
                work.project
                    .add_aliases(id, vec![(Form::Former, variant.clone())])?;
            }
            work.owners = Self::index(&work.project);
            // 同一异体全称仍可能定义更多简称，不能随重复的定义一起丢弃。
            for f in fragments {
                for b in &f.candidates.bindings {
                    if normalized(&f.text[b.full.clone()]) != normalized(&variant) {
                        continue;
                    }
                    let alias = &f.text[b.alias.clone()];
                    if let Some((owner, _)) = work.find(alias) {
                        if owner.id != id {
                            return Err(crate::fault::ambiguous(
                                alias,
                                &owner.aliases[0].original,
                                &variant,
                            ));
                        }
                    } else {
                        work.project.add_aliases(
                            id,
                            vec![(b.form, alias.replace(['\n', '\r', '\t'], ""))],
                        )?;
                        work.owners = Self::index(&work.project);
                    }
                }
            }
            let alt = work
                .find(&variant)
                .and_then(|(_, a)| a.tag.clone())
                .ok_or(Error::Invalid)?;
            work.alternatives
                .insert(alt, work.tag(&first).ok_or(Error::Invalid)?);
        }
        work.reserve_spellings();
        *self = work;
        Ok(())
    }
    /// 编辑时由持有原始视图的一端补齐精确写法，避免半角输入预览成全角原文的基础代号。
    pub fn locate_manual(&mut self, word: &str, locations: Vec<Occurrence>) {
        let key = normalized(word);
        self.occurrences.retain(|o| normalized(&o.word) != key);
        self.occurrences.extend(locations);
        self.reserve_spellings();
    }
    fn reserve_spellings(&mut self) {
        self.owners = Self::index(&self.project);
        for o in &self.occurrences {
            let Some((_, a)) = self.find(&o.word) else {
                continue;
            };
            if a.original != o.word
                && let Some(tag) = a.tag.clone()
            {
                let list = self.project.0.spellings.entry(tag).or_default();
                if !list.contains(&o.word) {
                    list.push(o.word.clone())
                }
            }
        }
    }
    pub fn edit(&mut self, version: u64, edit: PlanEdit) -> Result<()> {
        if self.version != version {
            return Err(Error::Stale);
        }
        let mut work = self.clone();
        work.apply(edit)?;
        work.reserve_spellings();
        work.version += 1;
        *self = work;
        Ok(())
    }
    fn apply(&mut self, edit: PlanEdit) -> Result<()> {
        match edit {
            PlanEdit::Toggle(word, on) => {
                let (e, a) = self.find(&word).ok_or(Error::Invalid)?;
                if !self.visible(&normalized(&word)) {
                    return Err(Error::Invalid);
                }
                if !on && self.project.rules().blocked(&word) {
                    return Err(Error::conflict(crate::ConflictKind::Mandatory));
                }
                if on && !a.confirmed {
                    let id = e.id;
                    self.project.confirm(id, &word)?;
                }
                self.choices.insert(normalized(&word), on);
            }
            PlanEdit::RenameFull(id, word, kind) => {
                if !self
                    .occurrences
                    .iter()
                    .any(|o| self.find(&o.word).is_some_and(|(e, _)| e.id == id))
                {
                    return Err(Error::Invalid);
                }
                let source = self
                    .project
                    .entities()
                    .iter()
                    .find(|e| e.active && e.id == id)
                    .ok_or(Error::Invalid)?;
                let old = source.aliases[0].original.clone();
                let old_key = normalized(&old);
                if source.from_blocklist()
                    || source
                        .aliases
                        .iter()
                        .any(|a| self.project.rules().blocked(&a.original))
                {
                    return Err(Error::conflict(crate::ConflictKind::Mandatory));
                }
                if self.project.rules().allowed(&word) {
                    return Err(Error::conflict(crate::ConflictKind::Rules));
                }
                if let Some((target, a)) = self.find(&word).filter(|(e, _)| e.id != id) {
                    if a.form != Form::Full {
                        return Err(crate::fault::ambiguous(
                            &word,
                            &target.aliases[0].original,
                            &old,
                        ));
                    }
                    // 只有历史卡但本文没有该全称时，不能仅凭简称把不同主体合并。
                    let key = normalized(&word);
                    if !self.visible(&key)
                        && !self
                            .occurrences
                            .iter()
                            .any(|o| normalized(&o.word).contains(&key))
                    {
                        return Err(Error::conflict(crate::ConflictKind::Duplicate));
                    }
                    let target_id = target.id;
                    let canonical = a.original.clone();
                    let stale = source
                        .aliases
                        .iter()
                        .filter_map(|a| a.tag.clone())
                        .collect::<BTreeSet<_>>();
                    // 公共目标默认保留，但已勾选的绑定简称不能随迁移丢失本批选择。
                    for alias in source
                        .aliases
                        .iter()
                        .skip(1)
                        .filter(|a| a.tag.is_some() && a.confirmed)
                    {
                        let selected = self.selected(&alias.original);
                        self.choices.insert(normalized(&alias.original), selected);
                    }
                    self.project.absorb_correction(id, target_id)?;
                    self.alternatives
                        .retain(|k, v| !stale.contains(k) && !stale.contains(v));
                    self.choices.remove(&old_key);
                    self.choices.insert(normalized(&canonical), true);
                    for o in &mut self.occurrences {
                        if normalized(&o.word) == old_key {
                            o.word = canonical.clone();
                            o.source = "manual";
                        }
                    }
                    return Ok(());
                }
                self.project.rename_entity_full(id, word.clone(), kind)?;
                for o in &mut self.occurrences {
                    if normalized(&o.word) == old_key {
                        o.word = word.clone();
                        o.source = "manual";
                    }
                }
                self.choices.remove(&old_key);
                self.choices.insert(normalized(&word), true);
            }
            PlanEdit::ConfirmHint(word, hint) => {
                if hint.source == "ModelFusion" {
                    let locations = self.model_locations(&word)?;
                    self.occurrences.extend(locations);
                }
                if let Some(full) = hint.linked_entity_original {
                    let id = self
                        .find(&full)
                        .ok_or(Error::conflict(crate::ConflictKind::Alias))?
                        .0
                        .id;
                    self.project
                        .add_aliases(id, vec![(hint.suggested_form, word.clone())])?;
                }
                self.owners = Self::index(&self.project);
                self.apply(PlanEdit::AddTerm(word, hint.suggested_kind))?;
            }
            PlanEdit::AddTerm(word, kind) => {
                if self.project.rules().allowed(&word) {
                    return Err(Error::conflict(crate::ConflictKind::Rules));
                }
                if self.find(&word).is_none() {
                    self.project.add(kind, word.clone(), vec![])?;
                    self.owners = Self::index(&self.project);
                }
                if !self.visible(&normalized(&word)) {
                    self.occurrences.push(Occurrence {
                        word: word.clone(),
                        source: "manual",
                        file: [0; 32],
                        location: String::new(),
                        snippet: String::new(),
                    });
                }
                self.apply(PlanEdit::Toggle(word, true))?;
            }
            PlanEdit::Merge(src, dest, form) => {
                if ![src, dest].into_iter().all(|id| {
                    self.occurrences
                        .iter()
                        .any(|o| self.find(&o.word).is_some_and(|(e, _)| e.id == id))
                }) {
                    return Err(Error::Invalid);
                }
                self.project.merge_entities(src, dest, form)?;
            }
            PlanEdit::ToggleRegions(on) => {
                for o in &self.occurrences {
                    if o.source == "region" && !self.project.rules().blocked(&o.word) {
                        self.choices.insert(normalized(&o.word), on);
                    }
                }
            }
        }
        Ok(())
    }
    /// A mobile export has no separate desktop review toolbar. Require
    /// an explicit choice for short aliases and overlapping public names.
    pub fn check_mobile_review(&self, options: &Options) -> Result<()> {
        let enabled = |word: &str, included: &BTreeSet<String>| {
            self.choices
                .get(&normalized(word))
                .copied()
                .unwrap_or_else(|| {
                    !options.excluded_originals.contains(word)
                        && (self.selected(word) || included.contains(word))
                })
        };
        let mut regions = BTreeSet::new();
        let mut public = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for o in &self.occurrences {
            if !seen.insert((&o.word, o.source)) {
                continue;
            }
            if let Some((_, a)) = self.find(&o.word)
                && !a.confirmed
                && a.form == Form::Short
                && a.original.chars().count() <= 2
                && !self.choices.contains_key(&normalized(&o.word))
            {
                return Err(Error::Review);
            }
            if o.source == "region" && enabled(&o.word, &options.included_regions) {
                regions.insert(normalized(&o.word));
            }
            if o.source == "public" && !enabled(&o.word, &options.included_public) {
                public.insert(normalized(&o.word));
            }
        }
        if public.iter().any(|p| regions.iter().any(|r| p.contains(r))) {
            return Err(Error::Residue);
        }
        Ok(())
    }
    pub fn preview(
        &self,
        base: &Project,
        inputs: &[Input<'_>],
        options: &Options,
    ) -> Result<MaskPreview> {
        if self.base != base.document_state()?
            || inputs.iter().any(|i| !self.files.contains(&i.hash()))
        {
            return Err(Error::Stale);
        }
        let mut opts = options.clone();
        for key in &self.pending_people {
            if !opts.confirmed_hints.keys().any(|w| normalized(w) == *key) {
                opts.excluded_originals.insert(key.clone());
            }
        }
        for (key, on) in &self.choices {
            opts.excluded_originals.retain(|w| normalized(w) != *key);
            opts.included_regions.retain(|w| normalized(w) != *key);
            opts.included_public.retain(|w| normalized(w) != *key);
            if !on {
                opts.excluded_originals.insert(key.clone());
                opts.confirmed_hints.retain(|w, _| normalized(w) != *key);
            } else if let Some((e, _)) = self.find(key) {
                if e.kind == Kind::Region {
                    opts.included_regions.insert(key.clone());
                } else if e.batch_public {
                    opts.included_public.insert(key.clone());
                }
            }
        }
        let mut next = self.project.clone();
        let output = next.render_plan(inputs, &opts, self, base)?;
        next.validate()?;
        Ok(MaskPreview {
            base: self.base,
            next,
            output,
        })
    }
    pub(super) fn canonical_tags(&self, mut text: String) -> String {
        for (alt, base) in &self.alternatives {
            text = text.replace(alt, base);
        }
        text
    }
    pub(super) fn variants(
        &self,
        blocks: &[Block],
    ) -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
        let mut all = BTreeMap::new();
        if !self.alternatives.is_empty() {
            for b in blocks {
                let mut by_tag = BTreeMap::<String, Vec<String>>::new();
                for (r, t) in &b.edits {
                    if self.alternatives.values().any(|x| x == t) {
                        by_tag
                            .entry(t.clone())
                            .or_default()
                            .push(b.text[r.clone()].into());
                    }
                }
                if !by_tag.is_empty() {
                    all.insert(b.location.clone(), by_tag);
                }
            }
        }
        all
    }
}
/// 只由扫描端记录。前端只能引用已返回的候选原文。
pub struct ModelLocation {
    pub occurrence: Occurrence,
    pub range: Range<usize>,
    pub anchor: Option<Range<usize>>,
}

#[derive(Clone)]
pub(super) struct ModelSite {
    pub(super) occurrence: Occurrence,
    pub(super) text_hash: Fingerprint,
    pub(super) range: Range<usize>,
}

impl MaskPlan {
    pub fn record_model_hints(&mut self, text: &str, hints: Vec<ModelLocation>) -> Result<()> {
        let text_hash = Sha256::digest(text.as_bytes()).into();
        for ModelLocation {
            occurrence,
            range,
            anchor,
        } in hints
        {
            let key = normalized(&occurrence.word);
            if !self.files.contains(&occurrence.file)
                || key.is_empty()
                || text.get(range.clone()).is_none_or(|s| normalized(s) != key)
                || self.project.rules().allowed(&key)
                || self.project.rules().blocked(&key)
                || anchor.as_ref().is_some_and(|r| {
                    text.get(r.clone())
                        .is_none_or(|s| self.project.rules().blocked(s))
                        || r.end <= range.start
                        || r.start >= range.end
                })
            {
                return Err(Error::Invalid);
            }
            self.model_sites.entry(key).or_default().push(ModelSite {
                occurrence,
                text_hash,
                range,
            });
        }
        Ok(())
    }

    pub fn has_model_word(&self, word: &str) -> bool {
        self.model_sites.contains_key(&normalized(word))
    }
    pub fn model_ranges(
        &self,
        file: Fingerprint,
        location: &str,
        text: &str,
        word: &str,
    ) -> Option<Vec<Range<usize>>> {
        let sites = self.model_sites.get(&normalized(word))?;
        let hash: Fingerprint = Sha256::digest(text.as_bytes()).into();
        Some(
            sites
                .iter()
                .filter(|s| {
                    s.occurrence.file == file
                        && s.occurrence.location == location
                        && s.text_hash == hash
                })
                .map(|s| s.range.clone())
                .collect(),
        )
    }

    fn model_locations(&self, word: &str) -> Result<Vec<Occurrence>> {
        Ok(self
            .model_sites
            .get(&normalized(word))
            .ok_or(Error::Invalid)?
            .iter()
            .map(|s| s.occurrence.clone())
            .collect())
    }

    pub(super) fn selected_sites(
        &self,
        options: &Options,
    ) -> BTreeMap<Fingerprint, BTreeMap<&str, Vec<&ModelSite>>> {
        let mut selected = BTreeMap::<_, BTreeMap<_, Vec<_>>>::new();
        for (key, sites) in &self.model_sites {
            let explicit = sites
                .iter()
                .any(|s| options.confirmed_hints.contains_key(&s.occurrence.word));
            if self.choices.get(key).copied().unwrap_or(explicit) {
                for site in sites {
                    selected
                        .entry(site.occurrence.file)
                        .or_default()
                        .entry(site.occurrence.location.as_str())
                        .or_default()
                        .push(site);
                }
            }
        }
        selected
    }
}

// 两类输入均已按用户选择过滤。只在匹配的文件、位置和原文内取并集，
// 包含取长词，交叉覆盖整个区间，不能丢掉任一端。相邻词仍分别编码。
pub(super) fn correct_hits(
    text: &str,
    hits: &mut Vec<crate::ner::Hit>,
    sites: &[&ModelSite],
) -> Result<()> {
    let digest: Fingerprint = Sha256::digest(text.as_bytes()).into();
    hits.extend(
        sites
            .iter()
            .filter(|s| s.text_hash == digest)
            .map(|s| crate::ner::Hit {
                start: s.range.start,
                end: s.range.end,
                review: false,
                kind: "confirmed",
            }),
    );
    hits.sort_by_key(|h| (h.start, std::cmp::Reverse(h.end)));
    let mut merged = Vec::<crate::ner::Hit>::with_capacity(hits.len());
    for hit in hits.drain(..) {
        if let Some(last) = merged.last_mut()
            && hit.start < last.end
        {
            if last.kind == "literal" || hit.kind == "literal" || last.review || hit.review {
                return Err(Error::conflict(crate::ConflictKind::Selection));
            }
            if hit.end > last.end {
                last.end = hit.end;
                last.kind = "merged";
            }
        } else {
            merged.push(hit);
        }
    }
    *hits = merged;
    Ok(())
}
