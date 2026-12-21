//! 仅用于开发期比较。只把合成的无量纲数和公式送进 IronCalc，绝不由它读写文件。
use crate::ooxml::{Result, child};
use ironcalc_base::{Model, cell::CellValue};
use roxmltree::Document;
use std::collections::BTreeMap;

pub fn evaluate(data: &str, sheet: &str) -> Result<BTreeMap<String, String>> {
    let mut model = Model::new_empty("Synthetic", "en", "UTC", "en")?;
    model.add_sheet("Sheet2")?;
    let mut positions = Vec::new();
    for (index, xml) in [(0, data), (1, sheet)] {
        let doc = Document::parse(xml)?;
        for c in doc
            .descendants()
            .filter(|n| n.has_tag_name("c") && !n.has_attribute("t"))
        {
            let addr = c.attribute("r").ok_or("缺少坐标")?;
            let (letter, row) = addr.split_at_checked(1).ok_or("坐标无效")?;
            if !letter.as_bytes()[0].is_ascii_uppercase() {
                return Err("仅测单字母列".into());
            }
            let column = i32::from(letter.as_bytes()[0] - b'A') + 1;
            let row = row.parse::<i32>()?;
            let input = if let Some(f) = child(c, "f") {
                positions.push((addr.to_owned(), index, row, column));
                format!("={}", f.text().ok_or("缺少公式")?)
            } else {
                child(c, "v")
                    .and_then(|v| v.text())
                    .ok_or("缺少常量")?
                    .to_owned()
            };
            model.set_user_input(index, row, column, input)?;
        }
    }
    model.evaluate();
    let mut results = BTreeMap::new();
    for (addr, index, row, col) in positions {
        let value = model.get_cell_value_by_index(index, row, col)?;
        match value {
            CellValue::Number(n) if n.is_finite() => {
                results.insert(addr, n.to_string());
            }
            _ => return Err(format!("{addr} 不能回填 {value:?}").into()),
        }
    }
    Ok(results)
}
