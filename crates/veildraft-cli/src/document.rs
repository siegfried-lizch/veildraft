use std::{env, ffi::OsString, fs, path::Path};
use veildraft_core::{Error, Result, document::*, model::AmountMode, storage};
fn format(path: &Path) -> Result<Format> {
    Format::parse(
        path.extension()
            .and_then(|s| s.to_str())
            .ok_or(Error::Document)?,
    )
}
fn id<const N: usize>(s: &str) -> Result<[u8; N]> {
    if !s.is_ascii() || s.len() != N * 2 {
        return Err(Error::Invalid);
    }
    let mut result = [0; N];
    for (i, b) in result.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| Error::Invalid)?;
    }
    Ok(result)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|v| format!("{v:02x}")).collect()
}
pub fn run(cmd: &str, args: &[OsString]) -> Result<()> {
    let src = Path::new(&args[1]);
    let kind = format(src)?;
    let out = match cmd {
        "doc-mask" | "doc-restore" => Some(Path::new(&args[2])),
        _ => None,
    };
    if let Some(p) = out
        && p.try_exists()?
    {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists).into());
    }
    let mut policy = Policy::default();
    let mut options = Options::default();
    let mut selection = Selection::default();
    let mut report = None;
    for arg in &args[2 + usize::from(out.is_some())..] {
        match arg.to_str().ok_or(Error::Invalid)? {
            "--scale-confirmed" => {
                options.mode = AmountMode::Scale;
                options.scale_confirmed = true;
            }
            s if cmd == "doc-mask" && s.starts_with("--region=") => {
                let name = &s["--region=".len()..];
                if name.trim().is_empty() {
                    return Err(Error::Invalid);
                }
                options.included_regions.insert(name.into());
            }
            "--pass" => options.mode = AmountMode::Pass,
            "--strip-revisions" => policy.revisions = Some(Revisions::Strip),
            "--mask-revisions" => policy.revisions = Some(Revisions::Mask),
            "--remove-images" => policy.images = Some(Images::Remove),
            "--keep-images-confirmed" => policy.images = Some(Images::KeepConfirmed),
            "--strip-ole" => policy.strip_ole = true,
            "--mask-sheets" => policy.mask_sheet_names = true,
            "--gb18030" => policy.encoding = Some(Encoding::Gb18030),
            "--utf16le" => policy.encoding = Some(Encoding::Utf16Le),
            "--utf16be" => policy.encoding = Some(Encoding::Utf16Be),
            s if s.starts_with("--column=") => {
                let (sheet, col) = s[9..].rsplit_once('!').ok_or(Error::Invalid)?;
                policy
                    .columns
                    .entry(sheet.into())
                    .or_default()
                    .insert(col.into());
            }
            s if s.starts_with("--batch=") => selection.batch = Some(id(&s[8..])?),
            s if s.starts_with("--file=") => selection.file = Some(id(&s[7..])?),
            s if s.starts_with("--report=") && cmd == "doc-restore" => {
                let path = Path::new(&s[9..]);
                if path.try_exists()? || Some(path) == out {
                    return Err(Error::conflict(veildraft_core::ConflictKind::DuplicateFile));
                }
                report = Some(path);
            }
            s if s.starts_with("--blackout=") && kind == Format::Pdf => {
                policy.pdf = PdfMode::Blackout(s[11..].parse().map_err(|_| Error::Invalid)?)
            }
            _ => return Err(Error::Invalid),
        }
    }
    if kind == Format::Pdf && cmd != "doc-scan" {
        let lib = if cfg!(windows) {
            "pdfium.dll"
        } else if cfg!(target_os = "macos") {
            "libpdfium.dylib"
        } else {
            "libpdfium.so"
        };
        bind_pdfium(&env::current_exe()?.with_file_name(lib))?;
        if let Some(p) = out
            && format(p)? == Format::Md
            && policy.pdf == PdfMode::Text
        {
            policy.pdf = PdfMode::Markdown
        }
    }
    let mut vault = super::open(&args[0])?;
    if src.metadata()?.len() > 128 << 20 {
        return Err(Error::Document);
    }
    let data = fs::read(src)?;
    let input = Input {
        format: kind,
        data: &data,
        policy: &policy,
    };
    let (result, path) = match (cmd, out) {
        ("doc-inspect", None) => {
            let review = vault.project().doc_inspect_files(&[input]).remove(0)?;
            let r = review.risks;
            println!(
                "指纹 {}，候选 {}，金额 {}，修订 {}，批注 {}，图片 {}，嵌入 {}，隐藏 {}，公式 {}，PDF 页数 {}，冲突 {}",
                hex(&review.file),
                review
                    .fragments
                    .iter()
                    .map(|f| f.candidates.hits.len())
                    .sum::<usize>(),
                review
                    .fragments
                    .iter()
                    .map(|f| f.amounts.len())
                    .sum::<usize>(),
                r.revisions,
                r.comments,
                r.images.len(),
                r.embedded.len(),
                r.hidden.len(),
                r.formulas,
                r.pages,
                r.collisions.len()
            );
            if kind == Format::Pptx {
                println!(
                    "演讲者备注 {} 页，图表缓存 {} 处",
                    r.notes_slides, r.chart_caches
                );
            }
            if let Some(info) = r.csv {
                println!(
                    "编码 {:?}，BOM {}，{} 行 {} 列",
                    info.encoding, info.bom, info.rows, info.columns
                );
                for sheet in r.sheets {
                    for (key, col) in sheet.columns {
                        if col.count > 0 {
                            println!(
                                "--column=CSV!{key} 数值 {}，建议金额列 {}",
                                col.count, col.suggested
                            );
                        }
                    }
                }
            }
            return Ok(());
        }
        ("doc-scan", None) => {
            let hits = vault.project().doc_scan_residue(kind, &data)?;
            if !hits.is_empty() {
                return Err(Error::Leaks(hits));
            }
            println!("当前映射清单未发现残留");
            return Ok(());
        }
        ("doc-mask", Some(path)) => {
            let mut export = vault.project_mut().doc_export_masked(&[input], &options)?;
            let file = export.files.pop().ok_or(Error::Invalid)?;
            if format(path)? != file.format {
                return Err(Error::Document);
            }
            println!(
                "批次 {}，原件 {}，处理金额 {}，公开锚点 {}",
                hex(&export.batch),
                hex(&file.file),
                file.amounts,
                file.anchors
            );
            (file.data, path)
        }
        ("doc-restore", Some(path)) => {
            if format(path)? != kind {
                return Err(Error::Document);
            }
            if selection.batch.is_none()
                && selection.file.is_none()
                && let Some(name) = src.file_name().and_then(|s| s.to_str())
            {
                selection.batch = vault.project().batch_for_filename(name, input)?;
            }
            let result = vault.project_mut().doc_save_restored(input, selection)?;
            let r = &result.report;
            println!(
                "准确 {}，纠偏 {}，需标黄复核 {}",
                r.total_exact_count, r.total_variant_count, r.total_suspect_count
            );
            if let Some(p) = report {
                let json = serde_json::to_vec_pretty(r).map_err(|_| Error::Invalid)?;
                vault.save()?;
                storage::write_new(p, &json)?;
                storage::write_new(path, &result.data)?;
                return Ok(());
            }
            (result.data, path)
        }
        _ => return Err(Error::Invalid),
    };
    vault.save()?;
    storage::write_new(path, &result)?;
    Ok(())
}
