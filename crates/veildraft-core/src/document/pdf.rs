use super::*;
use flate2::{Compression, write::ZlibEncoder};
use lopdf::{Document, Object, Stream, dictionary};
use pdfium_render::prelude::*;
use std::{io::Write, path::Path, sync::OnceLock};

static ENGINE: OnceLock<Pdfium> = OnceLock::new();
/// 只由宿主传入已核对的配套运行库绝对路径，绝不按文档目录或 PATH 搜索。
pub fn bind_pdfium(trusted_path: &Path) -> Result<()> {
    if !trusted_path.is_absolute() {
        return Err(Error::Pdfium);
    }
    let bindings = Pdfium::bind_to_library(trusted_path).map_err(|_| Error::Pdfium)?;
    ENGINE.set(Pdfium::new(bindings)).map_err(|_| Error::Pdfium)
}
fn invalid<T>(_: T) -> Error {
    Error::Document
}
fn open(data: &[u8]) -> Result<PdfDocument<'_>> {
    ENGINE
        .get()
        .ok_or(Error::Pdfium)?
        .load_pdf_from_byte_slice(data, None)
        .map_err(invalid)
}
// 无 CMap 时只接受标准西文编码。符号字体和自定义编码仍须有明确映射。
fn standard(doc: &Document, font: &lopdf::Dictionary) -> bool {
    let name = |key: &[u8]| font.get(key).and_then(Object::as_name).ok();
    if font.has(b"ToUnicode") {
        return false;
    }
    if name(b"Subtype") == Some(b"TrueType") {
        // PDF FontDescriptor 的 Symbolic 与 Nonsymbolic 互斥，缺失或冲突均拒绝。
        return matches!(
            name(b"Encoding"),
            Some(b"WinAnsiEncoding" | b"MacRomanEncoding")
        ) && font
            .get(b"FontDescriptor")
            .and_then(|r| doc.dereference(r))
            .and_then(|(_, obj)| obj.as_dict())
            .and_then(|desc| desc.get(b"Flags"))
            .and_then(Object::as_i64)
            .is_ok_and(|flags| flags >= 0 && flags & (4 | 32) == 32);
    }
    name(b"Subtype") == Some(b"Type1")
        && (!font.has(b"Encoding")
            || matches!(
                name(b"Encoding"),
                Some(b"WinAnsiEncoding" | b"MacRomanEncoding" | b"StandardEncoding")
            ))
        && matches!(
            name(b"BaseFont"),
            Some(
                b"Helvetica"
                    | b"Helvetica-Bold"
                    | b"Helvetica-Oblique"
                    | b"Helvetica-BoldOblique"
                    | b"Times-Roman"
                    | b"Times-Italic"
                    | b"Times-Bold"
                    | b"Times-BoldItalic"
                    | b"Courier"
                    | b"Courier-Bold"
                    | b"Courier-Oblique"
                    | b"Courier-BoldOblique"
            )
        )
}
fn mapped(doc: &Document, id: lopdf::ObjectId) -> bool {
    let Ok(fonts) = doc.get_page_fonts(id) else {
        return false;
    };
    !fonts.is_empty()
        && fonts.values().all(|font| {
            standard(doc, font)
                || font
                    .get(b"ToUnicode")
                    .and_then(|obj| doc.dereference(obj))
                    .and_then(|(_, o)| o.as_stream())
                    .and_then(|stream| stream.get_plain_content_with_limit(8 << 20))
                    .is_ok_and(|bytes| bytes.windows(7).any(|w| w == b"beginbf"))
        })
}
fn contains_image(obj: &PdfPageObject<'_>, depth: usize) -> Result<bool> {
    if depth > 16 {
        return Err(Error::Document);
    }
    if let Some(form) = obj.as_x_object_form_object() {
        for child in form.iter() {
            if contains_image(&child, depth + 1)? {
                return Ok(true);
            }
        }
    }
    Ok(obj.as_image_object().is_some())
}
pub(super) fn extract(data: &[u8], risks: &mut Risks) -> Result<Vec<String>> {
    let structure = Document::load_mem(data).map_err(invalid)?;
    let ids = structure.get_pages();
    if ids.is_empty() || ids.len() > 2000 || structure.is_encrypted() {
        return Err(Error::Document);
    }
    let doc = open(data)?;
    if doc.pages().len() as usize != ids.len() {
        return Err(Error::Document);
    }
    let mut bad = vec![];
    let mut pages = vec![];
    for (i, id) in ids.values().enumerate() {
        let page = doc.pages().get(i as i32).map_err(invalid)?;
        if page.objects().is_empty() {
            pages.push(String::new());
            continue;
        }
        let text = page.text().map_err(invalid)?;
        let chars = text.chars();
        let mut value = String::new();
        let mut ok = mapped(&structure, *id) && chars.len() <= 1_000_000;
        // 用实际绘制面积判断扫描底图，累计分块图像。含图片的 Form 按外框保守计入。
        let area = page.width().value * page.height().value;
        let mut covered = 0.0;
        for (index, object) in page.objects().iter().enumerate() {
            if contains_image(&object, 0)? {
                risks.images.push(format!("第{}页图片{}", i + 1, index + 1));
                let bounds = object.bounds().map_err(invalid)?.to_rect();
                covered += bounds.width().value.abs() * bounds.height().value.abs();
            }
        }
        if !covered.is_finite() || !area.is_finite() || covered >= area * 0.5 {
            ok = false;
        }
        if ok {
            for j in 0..chars.len() {
                let c = chars.get(j).map_err(invalid)?;
                let ch = c.unicode_char().unwrap_or('\u{fffd}');
                // 锁定的 0.9.7 包装器在底层返回 0（无错误）时返回 true。
                if !ch.is_whitespace()
                    && !matches!(ch, '\u{f0b7}' | '\u{f0a7}' | '\u{f0d8}' | '\u{f0fc}')
                    && (!c.has_unicode_map_error().map_err(invalid)?
                        || matches!(ch, '\0' | '\u{fffd}' | '\u{e000}'..='\u{f8ff}'))
                {
                    ok = false;
                    break;
                }
                value.push(ch);
            }
        }
        if !ok || value.trim().is_empty() {
            bad.push(i + 1)
        }
        pages.push(value);
    }
    if !bad.is_empty() {
        return Err(Error::Scanned(bad));
    }
    Ok(pages)
}
fn cover(
    page: &PdfPage<'_>,
    cfg: &PdfRenderConfig,
    rect: PdfRect,
    bitmap: &mut [u8],
    w: i32,
    h: i32,
) -> Result<()> {
    let (a, b) = page
        .points_to_pixels(rect.left(), rect.top(), cfg)
        .map_err(invalid)?;
    let (c, d) = page
        .points_to_pixels(rect.right(), rect.bottom(), cfg)
        .map_err(invalid)?;
    let x = a.min(c).saturating_sub(4).max(0);
    let y = b.min(d).saturating_sub(4).max(0);
    let z = a.max(c).saturating_add(4).min(w);
    let end = b.max(d).saturating_add(4).min(h);
    if z <= x || end <= y || a == c || b == d {
        return Err(Error::Risk {
            kind: crate::RiskKind::Coordinates,
            part: None,
        });
    }
    for row in y..end {
        bitmap[((row * w + x) * 4) as usize..((row * w + z) * 4) as usize].fill(0);
    }
    Ok(())
}
pub(super) fn blackout(data: &[u8], block: &Block, dpi: u16) -> Result<Vec<u8>> {
    if !(200..=300).contains(&dpi) {
        return Err(Error::Document);
    }
    let doc = open(data)?;
    let mut out = Document::with_version("1.5");
    let root = out.new_object_id();
    let mut kids = vec![];
    let cfg = PdfRenderConfig::new()
        .scale_page_by_factor(f32::from(dpi) / 72.0)
        .render_annotations(false)
        .render_form_data(false);
    let mut cursor = 0;
    let mut pixels = 0u64;
    for i in 0..doc.pages().len() {
        let page = doc.pages().get(i).map_err(invalid)?;
        let width = page.width().value;
        let height = page.height().value;
        let area = width * height * (f32::from(dpi) / 72.0).powi(2);
        if !(1.0..=32_000_000.0).contains(&area) || width.max(height) > 7000.0 {
            return Err(Error::Document);
        }
        pixels += area as u64;
        if pixels > 180_000_000 {
            return Err(Error::Document);
        }
        let bitmap = page.render_with_config(&cfg).map_err(invalid)?;
        let (w, h) = (bitmap.width(), bitmap.height());
        let mut rgba = bitmap.as_rgba_bytes();
        if w <= 0 || h <= 0 || rgba.len() != w as usize * h as usize * 4 {
            return Err(Error::Document);
        }
        let text = page.text().map_err(invalid)?;
        let chars = text.chars();
        if i > 0 {
            cursor += 3
        }
        for j in 0..chars.len() {
            let c = chars.get(j).map_err(invalid)?;
            let ch = c.unicode_char().ok_or(Error::Document)?;
            if !block.text.get(cursor..).is_some_and(|s| s.starts_with(ch)) {
                return Err(Error::conflict(crate::ConflictKind::Coordinates));
            }
            let index = block.edits.partition_point(|(r, _)| r.end <= cursor);
            if !ch.is_whitespace()
                && block
                    .edits
                    .get(index)
                    .is_some_and(|(r, _)| r.contains(&cursor))
            {
                let rect = c.tight_bounds().map_err(invalid)?;
                cover(&page, &cfg, rect, &mut rgba, w, h)?;
                if let Ok(rect) = c.loose_bounds()
                    && rect.width().value > 0.0
                    && rect.height().value > 0.0
                {
                    cover(&page, &cfg, rect, &mut rgba, w, h)?
                }
            }
            cursor += ch.len_utf8();
        }
        let mut rgb = ZlibEncoder::new(Vec::new(), Compression::fast());
        for row in rgba.chunks_exact(w as usize * 4) {
            let bytes: Vec<u8> = row
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|px| px[..3].iter().copied())
                .collect();
            rgb.write_all(&bytes)?;
        }
        let image=out.add_object(Stream::new(dictionary!{"Type"=>"XObject","Subtype"=>"Image","Width"=>w,"Height"=>h,"ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8,"Filter"=>"FlateDecode"},rgb.finish()?));
        let contents = out.add_object(Stream::new(
            dictionary! {},
            format!("q {width:.4} 0 0 {height:.4} 0 0 cm /Im Do Q").into_bytes(),
        ));
        let page=out.add_object(dictionary!{"Type"=>"Page","Parent"=>root,"MediaBox"=>vec![0.into(),0.into(),width.into(),height.into()],"Resources"=>dictionary!{"XObject"=>dictionary!{"Im"=>image}},"Contents"=>contents});
        kids.push(Object::Reference(page));
    }
    if cursor != block.text.len() {
        return Err(Error::conflict(crate::ConflictKind::Coordinates));
    }
    out.objects.insert(
        root,
        dictionary! {"Type"=>"Pages","Count"=>kids.len() as i64,"Kids"=>kids}.into(),
    );
    let catalog = out.add_object(dictionary! {"Type"=>"Catalog","Pages"=>root});
    out.trailer.set("Root", catalog);
    let mut bytes = vec![];
    out.save_to(&mut bytes)?;
    Ok(bytes)
}
pub(super) fn verify_raster(data: &[u8]) -> Result<()> {
    let doc = Document::load_mem(data).map_err(invalid)?;
    let pages = doc.get_pages();
    if pages.is_empty()
        || doc.trailer.has(b"Info")
        || doc.catalog().map_err(invalid)?.has(b"Metadata")
    {
        return Err(Error::Document);
    }
    for id in pages.values() {
        let content = doc
            .get_page_content_with_limit(*id, 4096)
            .map_err(invalid)?;
        let commands = lopdf::content::Content::decode(&content).map_err(invalid)?;
        if !doc.get_page_fonts(*id).map_err(invalid)?.is_empty()
            || doc.get_page_images(*id).map_err(invalid)?.len() != 1
            || !commands
                .operations
                .iter()
                .map(|op| op.operator.as_str())
                .eq(["q", "cm", "Do", "Q"])
        {
            return Err(Error::Document);
        }
    }
    Ok(())
}
