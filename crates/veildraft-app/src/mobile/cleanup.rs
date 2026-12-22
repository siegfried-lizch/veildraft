use super::*;
use std::fs;
use veildraft_core::storage;

#[derive(Default)]
struct Cleanup {
    removed: usize,
    failed: usize,
}
impl Cleanup {
    fn sweep(&mut self, dir: &Path, keep: &[PathBuf], depth: u8) {
        if depth > 24 || folder::directory(dir).as_deref().ok() != Some(dir) {
            self.failed += 1;
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            self.failed += 1;
            return;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                self.failed += 1;
                continue;
            };
            let path = entry.path();
            if keep.contains(&path) {
                continue;
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() => {
                    self.sweep(&path, keep, depth + 1);
                    let _ = fs::remove_dir(&path);
                }
                Ok(t) if t.is_file() && fs::remove_file(path).is_ok() => self.removed += 1,
                _ => self.failed += 1,
            }
        }
    }
}
impl Session {
    pub(super) fn cleanup(&self, v: &Value) -> Result<Value> {
        let keep: Vec<PathBuf> = v
            .get("keepPaths")
            .cloned()
            .map(parse)
            .transpose()?
            .unwrap_or_default();
        for p in &keep {
            self.check_file(p)?
        }
        let scope = v
            .get("scope")
            .map_or(Some("All"), Value::as_str)
            .ok_or_else(invalid)?;
        if !matches!(scope, "Inbox" | "Outbox" | "All") {
            return Err(invalid());
        }
        if scope == "All" {
            lock(&self.app.quick).forget_review();
        }
        let mut c = Cleanup::default();
        if scope != "Inbox" {
            c.sweep(&self.cache.join("outbox"), &keep, 0)
        }
        if scope != "Outbox" {
            c.sweep(&self.cache.join("inbox"), &keep, 0);
            c.sweep(&self.device.root.join("files"), &keep, 0);
        }
        Ok(json!({"removedFiles":c.removed,"failedFiles":c.failed}))
    }
    pub(super) fn clear(&self, v: Value) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct ClearRequest {
            #[serde(default)]
            scope: quick::Scope,
            #[serde(default)]
            include_readonly_packs: bool,
        }
        let request: ClearRequest = parse(v.clone())?;
        let packs = request.include_readonly_packs;
        let all = request.scope == quick::Scope::All;
        let disk = request.scope != quick::Scope::MemoryOnly;
        let mut out = quick::clear(&self.app, parse(v)?)?;
        let mut failed = out["failedCount"].as_u64().unwrap_or_default();
        let mut deleted = 0;
        if packs && disk {
            for id in self.ids()? {
                if self.delete_pack(&id).is_ok() {
                    deleted += 1
                } else {
                    failed += 1
                }
            }
            if all {
                lock(&self.pending).take();
                lock(&self.app.quick).clear_views();
                lock(&self.app.rules).take();
                if self.device.key.is_some() {
                    let quick_dir = self.device.root.join("quick");
                    if quick_dir.try_exists()?
                        && fs::read_dir(folder::directory(&quick_dir)?)?
                            .next()
                            .is_some()
                        && failed == 0
                    {
                        failed += 1;
                    }
                    let mut rules_failed = false;
                    let pack_failed = failed != 0;
                    for name in [
                        "global-rules.age",
                        "global-rules.json",
                        "identity.sealed",
                        "readonly-packs/identity.sealed",
                        "mobile-settings.json",
                        "host-id.json",
                    ] {
                        if (name == "host-id.json"
                            && (failed > 0
                                || !veildraft_core::quick::list(&self.device.root)?.is_empty()))
                            || (name == "identity.sealed" && rules_failed)
                            || (name == "readonly-packs/identity.sealed" && pack_failed)
                        {
                            continue;
                        }
                        let path = self.device.root.join(name);
                        match storage::check_optional_file(&path) {
                            Ok(false) => {}
                            Ok(true) if fs::remove_file(path).is_ok() => {}
                            _ => {
                                failed += 1;
                                rules_failed = true;
                            }
                        }
                    }
                    let mut prefs = lock(&self.mobile().settings);
                    let lite = settings::status(&self.app)["availableModes"]
                        .as_array()
                        .is_some_and(|m| m.contains(&json!("localLite")));
                    *prefs = settings::Settings {
                        recognition_mode: if lite {
                            settings::RecognitionMode::LocalLite
                        } else {
                            settings::RecognitionMode::RuleOnly
                        },
                        person_hints: lite,
                        ..Default::default()
                    };
                    self.release();
                }
                failed += self.cleanup(&json!({}))?["failedFiles"]
                    .as_u64()
                    .unwrap_or_default();
            }
        }
        out["deletedPackCount"] = json!(deleted);
        out["failedCount"] = json!(failed);
        Ok(out)
    }
}
