use veildraft_core::document::{Images, Policy, Revisions};

use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

pub const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:v="urn:schemas-microsoft-com:vml""#;
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4, 0,
    0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 248, 15, 0, 1, 5, 1, 1,
    39, 24, 227, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
#[derive(Default)]
pub struct Doc {
    pub body: String,
    rels: Vec<(String, String, String, bool)>, // id, type suffix/full, target, external
    extra: Vec<(String, Vec<u8>)>,
    overrides: Vec<(String, String)>,
    settings_rels: Option<String>,
    theme_blip: bool,
}

fn p(t: &str) -> String {
    format!("<w:p><w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r></w:p>")
}

impl Doc {
    pub fn new(paras: &[&str]) -> Self {
        Self {
            body: paras.iter().map(|t| p(t)).collect(),
            ..Default::default()
        }
    }
    pub fn build(&self) -> Vec<u8> {
        let mut parts: Vec<(String, Vec<u8>)> = vec![];
        let mut ov = String::from(
            r#"<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/><Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>"#,
        );
        for (n, t) in &self.overrides {
            ov.push_str(&format!(r#"<Override PartName="{n}" ContentType="{t}"/>"#));
        }
        parts.push(("[Content_Types].xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="wdp" ContentType="image/vnd.ms-photo"/><Default Extension="xlsx" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"/>{ov}</Types>"#).into_bytes()));
        parts.push(("_rels/.rels".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#).into_bytes()));
        parts.push(("docProps/core.xml".into(), br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator>tester</dc:creator></cp:coreProperties>"#.to_vec()));
        let mut rels = format!(
            r#"<Relationship Id="rIdS" Type="{R}/styles" Target="styles.xml"/><Relationship Id="rIdT" Type="{R}/settings" Target="settings.xml"/><Relationship Id="rIdH" Type="{R}/theme" Target="theme/theme1.xml"/>"#
        );
        for (id, ty, target, ext) in &self.rels {
            let ty = if ty.starts_with("http") {
                ty.clone()
            } else {
                format!("{R}/{ty}")
            };
            let mode = if *ext {
                r#" TargetMode="External""#
            } else {
                ""
            };
            rels.push_str(&format!(
                r#"<Relationship Id="{id}" Type="{ty}" Target="{target}"{mode}/>"#
            ));
        }
        parts.push(("word/_rels/document.xml.rels".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#).into_bytes()));
        parts.push(("word/document.xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NS}><w:body>{}<w:sectPr/></w:body></w:document>"#, self.body).into_bytes()));
        parts.push(("word/styles.xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:eastAsia="宋体"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:styleId="a"><w:name w:val="Normal"/></w:style></w:styles>"#).into_bytes()));
        let tpl = if self.settings_rels.is_some() {
            r#"<w:attachedTemplate r:id="rId1"/>"#
        } else {
            ""
        };
        parts.push(("word/settings.xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:settings {NS}>{tpl}<w:defaultTabStop w:val="420"/></w:settings>"#).into_bytes()));
        if let Some(t) = &self.settings_rels {
            parts.push(("word/_rels/settings.xml.rels".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/attachedTemplate" Target="{t}" TargetMode="External"/></Relationships>"#).into_bytes()));
        }
        let fill = if self.theme_blip {
            r#"<a:bgFillStyleLst><a:blipFill><a:blip r:embed="rId1"/></a:blipFill></a:bgFillStyleLst>"#
        } else {
            "<a:bgFillStyleLst/>"
        };
        parts.push(("word/theme/theme1.xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{R}" name="Office"><a:themeElements><a:fmtScheme name="Office">{fill}</a:fmtScheme></a:themeElements></a:theme>"#).into_bytes()));
        if self.theme_blip {
            parts.push(("word/theme/_rels/theme1.xml.rels".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/image" Target="../media/image9.png"/></Relationships>"#).into_bytes()));
            parts.push(("word/media/image9.png".into(), PNG.to_vec()));
        }
        parts.extend(self.extra.iter().cloned());
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (n, d) in parts {
            z.start_file(n, SimpleFileOptions::default()).unwrap();
            z.write_all(&d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }
}

pub fn pol(images: Option<Images>, ole: bool) -> Policy {
    Policy {
        images,
        revisions: Some(Revisions::Mask),
        strip_ole: ole,
        ..Default::default()
    }
}

pub const CO: &str = "苏州市星屿零号置业发展有限公司";
pub fn sample(id: &str) -> Doc {
    let co = CO;
    let base = Doc::new(&[
        &format!("{co}（以下简称“星屿置业”）拟开展整合。"),
        "星屿置业将负责实施。",
    ]);
    match id {
        "0" => base,
        "1" => Doc::new(&[
            &format!("{co}（以下简称“星屿置业”）拟开展整合。"),
            "苏州星屿零号置业发展有限公司（以下简称“星屿置业”）负责实施。",
        ]),
        "2a" => Doc::new(&[
            "预祝苏州相城星屿零号资本投资有限公司（以下简称“星屿资本”）发展顺利。",
            "星屿资本负责落实。",
        ]),
        "2c" => Doc::new(&[
            "苏州市相城区星屿零号置业发展有限公司（以下简称“星屿置业”）拟开展整合。",
            "星屿置业负责实施。",
        ]),
        "3" => Doc::new(&[&format!("{co}委托苏州云帆示例贸易有限公司提供服务。")]),
        "4" => {
            let mut br = Doc::new(&["前言"]);
            br.body.push_str("<w:p><w:r><w:t>苏州市星屿零号置业</w:t><w:br/><w:t>发展有限公司负责实施</w:t></w:r></w:p>");
            br
        }
        "5" => {
            let mut tpl = base;
            tpl.settings_rels = Some(
                "file:///C:/Users/demo/AppData/Roaming/Microsoft/Templates/公司汇报模板.dotx"
                    .into(),
            );
            tpl
        }
        "6" => {
            let mut theme = base;
            theme.theme_blip = true;
            theme
        }
        "7" => {
            let mut hd = base;
            hd.body.push_str(r#"<w:p><w:r><w:drawing><wp:inline><wp:docPr id="1" name="图片 1"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="a.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdI"><a:extLst><a:ext uri="{BEBA8EAE-BF5A-486C-A8C5-ECC9F3942E4B}"><a14:imgProps xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><a14:imgLayer r:embed="rIdW"/></a14:imgProps></a:ext></a:extLst></a:blip></pic:blipFill><pic:spPr/></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#);
            hd.rels.push((
                "rIdI".into(),
                "image".into(),
                "media/image1.png".into(),
                false,
            ));
            hd.rels.push((
                "rIdW".into(),
                "http://schemas.microsoft.com/office/2007/relationships/hdphoto".into(),
                "media/hdphoto1.wdp".into(),
                false,
            ));
            hd.extra
                .push(("word/media/image1.png".into(), PNG.to_vec()));
            hd.extra
                .push(("word/media/hdphoto1.wdp".into(), b"II\xbc\x01".to_vec()));
            hd
        }
        "8" => {
            let mut alt = base;
            alt.body.push_str(r#"<w:p><w:r><w:drawing><wp:inline><wp:docPr id="1" name="图片 1" descr="苏州云帆示例贸易有限公司现场照片"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="a.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdI"/></pic:blipFill><pic:spPr/></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#);
            alt.rels.push((
                "rIdI".into(),
                "image".into(),
                "media/image1.png".into(),
                false,
            ));
            alt.extra
                .push(("word/media/image1.png".into(), PNG.to_vec()));
            alt
        }
        "9" => {
            let book = super::modify(super::EXCEL, "xl/sharedStrings.xml", "虚构Q7样本", CO);
            let mut emb = base;
            emb.body.push_str(r#"<w:p><w:r><w:drawing><wp:inline><wp:docPr id="2" name="图表 1"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rIdC"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#);
            emb.rels.push((
                "rIdC".into(),
                "chart".into(),
                "charts/chart1.xml".into(),
                false,
            ));
            emb.extra.push(("word/charts/chart1.xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="{R}"><c:chart><c:plotArea/></c:chart><c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#).into_bytes()));
            emb.extra.push(("word/charts/_rels/chart1.xml.rels".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/package" Target="../embeddings/Microsoft_Excel_Worksheet.xlsx"/></Relationships>"#).into_bytes()));
            emb.extra.push((
                "word/embeddings/Microsoft_Excel_Worksheet.xlsx".into(),
                book,
            ));
            emb.overrides.push((
                "/word/charts/chart1.xml".into(),
                "application/vnd.openxmlformats-officedocument.drawingml.chart+xml".into(),
            ));
            emb
        }
        "10" => {
            let mut cx = base;
            cx.extra.push((
                "customXml/item1.xml".into(),
                "<?xml version=\"1.0\"?><root><org>苏州云帆示例贸易有限公司</org></root>"
                    .as_bytes()
                    .to_vec(),
            ));
            cx
        }
        "11" => {
            let mut sdt = base;
            sdt.body.push_str(r#"<w:sdt><w:sdtPr><w:alias w:val="苏州云帆示例贸易有限公司"/><w:tag w:val="x"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>甲方盖章</w:t></w:r></w:p></w:sdtContent></w:sdt>"#);
            sdt
        }
        "12" => {
            let mut fld = base;
            fld.body.push_str(r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> INCLUDEPICTURE "http://img.example.invalid/a.png" \* MERGEFORMATINET </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#);
            fld
        }
        "13" => {
            let mut tb = base;
            tb.body.push_str(&format!(r#"<w:p><w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor><wp:docPr id="3" name="文本框 3"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:txbx><w:txbxContent><w:p><w:r><w:t>{co}盖章</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape><v:textbox><w:txbxContent><w:p><w:r><w:t>{co}盖章</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r><w:r><w:t>正文继续</w:t></w:r></w:p>"#));
            tb
        }
        "14" => {
            let mut tbl = base;
            tbl.body.push_str(r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>序号</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>单位名称</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>金额（万元）</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>苏州云帆示例贸易有限公司</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>1,234.56</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#);
            tbl
        }
        "15" => {
            let mut hl = base;
            hl.body.push_str(r#"<w:p><w:hyperlink r:id="rIdL" w:tooltip="官网"><w:r><w:t>点此访问</w:t></w:r></w:hyperlink></w:p>"#);
            hl.rels.push((
                "rIdL".into(),
                "hyperlink".into(),
                "https://example.invalid/".into(),
                true,
            ));
            hl
        }
        "16" => {
            let mut bm = base;
            bm.body.push_str(r#"<w:p><w:bookmarkStart w:id="0" w:name="苏州云帆示例贸易有限公司"/><w:r><w:t>见附件</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#);
            bm
        }
        _ => panic!("未知样本 {id}"),
    }
}
