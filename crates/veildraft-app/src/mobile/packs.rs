use super::*;
use crate::{dto::hex, project::SecretField, state::Progress};
use veildraft_core::{
    model::Project,
    quick as disk, storage,
    vault::{InspectedPack, MAX_PACK, ProjectHandoverPackage},
};

pub(super) fn readonly() -> Failure {
    Failure::Mobile("ERR_MOBILE_PACK_READONLY", "手机端仅支持只读还原")
}

fn summary(pkg: &ProjectHandoverPackage, p: &Project) -> Value {
    json!({"projectId":hex(&p.id()),"projectName":p.name(),"sourceRevision":pkg.source_revision,
        "exportedAt":pkg.exported_at,"exportedByAppVersion":pkg.app_version,"entityCount":p.entities().len(),
        "activeEntityCount":p.entities().iter().filter(|e|e.active).count(),"batchCount":p.batches().len(),
        "batchIds":p.batches().iter().map(|b|hex(&b.id)).collect::<Vec<_>>(),"readonly":true})
}
fn target(item: Value) -> Value {
    json!({"targetKind":"ReadonlyPack","targetId":item["projectId"],"displayTitle":item["projectName"],"shortCode":null,"createdAt":item["importedAt"],"basis":"PackProjectMatch","basisLabel":"项目代号吻合","scoreBand":"Low","similarityPercent":null,"pack":item})
}
impl Session {
    fn pack_root(&self) -> Result<PathBuf> {
        if self.device.key.is_none() {
            return Err(invalid());
        }
        Ok(folder::subdir(
            &self.device.root,
            Path::new("readonly-packs"),
        )?)
    }
    pub(super) fn ids(&self) -> Result<Vec<String>> {
        let mut ids = vec![];
        if self.device.key.is_some() {
            for entry in std::fs::read_dir(self.pack_root()?)? {
                let entry = entry?;
                let name = entry.file_name();
                if let Some(id) = name
                    .to_str()
                    .and_then(|s| s.strip_suffix(".age"))
                    .filter(|id| disk::valid_id(id))
                {
                    ids.push(id.to_owned());
                }
            }
        }
        ids.sort();
        Ok(ids)
    }
    fn pack(&self, id: &str) -> Result<(Value, Project)> {
        let root = self.pack_root()?;
        let (pkg, p) = disk::load_readonly(&root, id)?;
        let mut item = summary(&pkg, &p);
        let modified = std::fs::metadata(root.join(format!("{id}.age")))?.modified()?;
        item["importedAt"] = json!(
            modified
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| invalid())?
                .as_secs()
        );
        Ok((item, p))
    }
    pub(super) fn list_packs(&self) -> Result<Value> {
        let items = self
            .ids()?
            .iter()
            .map(|id| self.pack(id).map(|p| p.0))
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({"packs":items}))
    }
    pub(super) fn inspect_pack(&self, mut v: Value, ch: &Channel<ProgressDto>) -> Result<Value> {
        lock(&self.pending).take();
        let path = Path::new(v["path"].as_str().ok_or_else(invalid)?);
        self.check_file(path)?;
        if path
            .extension()
            .is_none_or(|s| !s.eq_ignore_ascii_case("veildraft-pack"))
            || path.metadata()?.len() > MAX_PACK
        {
            return Err(invalid());
        }
        let bytes = storage::read_file(path)?;
        let password: SecretField = parse(v["password"].take())?;
        let mut progress = Progress::new(&self.app, task_id(&v)?, Some(ch));
        progress.send("Decrypting", 0, 1, "正在解密校验", true);
        let pack = InspectedPack::open(&bytes, password.0)?;
        progress.check()?;
        let (pkg, p) = pack.decode()?;
        let mut out = summary(&pkg, &p);
        let id = InspectedPack::session_id()?;
        out["packSessionId"] = json!(id);
        out["alreadyImported"] = json!(self.ids()?.contains(&hex(&p.id())));
        progress.check()?;
        *lock(&self.pending) = Some((id, pack));
        Ok(out)
    }
    pub(super) fn import_pack(&self, v: &Value) -> Result<Value> {
        let mut pending = lock(&self.pending);
        let (_, pack) = pending
            .as_ref()
            .filter(|(id, _)| v["packSessionId"] == *id)
            .ok_or_else(invalid)?;
        let id = hex(&pack.decode()?.1.id());
        let replace = flag(v, "overwriteSameProject", true)?;
        if !replace && self.ids()?.contains(&id) {
            return Err(readonly());
        }
        disk::save_readonly(&self.pack_root()?, pack, replace)?;
        pending.take();
        lock(&self.app.quick).clear_views();
        Ok(json!({"pack":self.pack(&id)?.0,"readonly":true}))
    }
    pub(super) fn delete_pack(&self, id: &str) -> Result<Value> {
        self.pack(id)?;
        std::fs::remove_file(self.pack_root()?.join(format!("{id}.age")))?;
        lock(&self.app.quick).clear_views();
        Ok(json!({"deleted":true,"projectId":id}))
    }
    pub(super) fn preview_pack(&self, v: &Value, ch: &Channel<ProgressDto>) -> Result<Value> {
        let (item, p) = self.pack(v["targetId"].as_str().ok_or_else(invalid)?)?;
        let mut out = quick::preview_pack(
            &self.app,
            parse(v["source"].clone())?,
            p,
            v["projectBatchId"].as_str(),
            task_id(v)?,
            ch,
        )?;
        out["matchedTarget"] = target(item);
        Ok(out)
    }
    pub(super) fn add_packs(&self, out: &mut Value, source: Value) -> Result<()> {
        let source = parse(source)?;
        for id in self.ids()? {
            let (item, p) = self.pack(&id)?;
            if quick::pack_matches(&source, &p)? {
                out["candidates"]
                    .as_array_mut()
                    .ok_or_else(invalid)?
                    .push(target(item));
                if !matches!(
                    out["candidates"][0]["basis"].as_str(),
                    Some("ShortCodeAndContent" | "ShortCodeOnly")
                ) {
                    out["resolution"] = json!("AmbiguousNeedPick");
                    out.as_object_mut()
                        .ok_or_else(invalid)?
                        .remove("restorePreview");
                }
            }
        }
        Ok(())
    }
}
