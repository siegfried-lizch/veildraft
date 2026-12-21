//! RFC 4180 字段的原始区间以解码后的 UTF-8 字节计，行尾、空格、引号按原样保留。
use super::*;
use crate::ner::security;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Default)]
pub(super) struct Layout {
    source: String,
    fields: Vec<Range<usize>>,
}
pub(super) struct Cell {
    pub(super) span: Range<usize>,
    key: String,
    row: usize,
    pub location: String,
    pub text: String,
}

pub(super) fn key(mut index: usize) -> String {
    let mut letters = Vec::new();
    while index > 0 {
        index -= 1;
        letters.push((b'A' + (index % 26) as u8) as char);
        index /= 26;
    }
    letters.into_iter().rev().collect()
}

fn delimiter(source: &str) -> u8 {
    let mut quoted = false;
    let mut counts = [0; 4];
    let choices = b",\t;|";
    for c in source.bytes() {
        if c == b'"' {
            quoted = !quoted
        }
        if !quoted {
            if matches!(c, b'\n' | b'\r') {
                break;
            }
            if let Some(i) = choices.iter().position(|d| *d == c) {
                counts[i] += 1
            }
        }
    }
    let mut best = 0;
    for i in 1..4 {
        if counts[i] > counts[best] {
            best = i
        }
    }
    choices[best]
}
pub(super) fn parse(source: &str) -> Result<Vec<Cell>> {
    let sep = delimiter(source);
    let bytes = source.as_bytes();
    let mut fields = vec![];
    let (mut pos, mut row, mut col) = (0, 1, 1);
    let mut width = None;
    if bytes.is_empty() {
        return Err(Error::Document);
    }
    loop {
        if fields.len() >= 500_000 {
            return Err(Error::Risk {
                kind: crate::RiskKind::CsvLimit,
                part: None,
            });
        }
        let start = pos;
        let text = if bytes.get(pos) == Some(&b'"') {
            pos += 1;
            loop {
                match bytes.get(pos) {
                    Some(b'"') if bytes.get(pos + 1) == Some(&b'"') => pos += 2,
                    Some(b'"') => {
                        pos += 1;
                        break;
                    }
                    Some(_) => pos += 1,
                    None => return Err(Error::Document),
                }
            }
            source[start + 1..pos - 1].replace("\"\"", "\"")
        } else {
            while let Some(&c) = bytes.get(pos) {
                match c {
                    b'\r' | b'\n' => break,
                    c if c == sep => break,
                    b'"' => return Err(Error::Document),
                    _ => pos += 1,
                }
            }
            source[start..pos].to_string()
        };
        let key = key(col);
        fields.push(Cell {
            span: start..pos,
            location: format!("CSV!{key}{row}"),
            key,
            row,
            text,
        });
        if bytes.get(pos) == Some(&sep) {
            pos += 1;
            col += 1;
            continue;
        }
        if *width.get_or_insert(col) != col {
            return Err(Error::Risk {
                kind: crate::RiskKind::CsvWidth,
                part: None,
            });
        }
        match bytes.get(pos) {
            None => break,
            Some(b'\r') if bytes.get(pos + 1) == Some(&b'\n') => pos += 2,
            Some(b'\n') => pos += 1,
            _ => return Err(Error::Document),
        }
        if pos == bytes.len() {
            break;
        }
        row += 1;
        col = 1;
    }
    Ok(fields)
}

// 带符号的纯十进制数不是公式。不能放行 -1+2、+命令、引号内或空白后的公式。
pub(super) fn safe(text: &str) -> Result<()> {
    static SIGNED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[+-](?:(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)(?:\.[0-9]+)?|\.[0-9]+)%?$")
            .unwrap()
    });
    let value = text
        .trim_start_matches(|c: char| {
            c.is_whitespace() || c.is_control() || matches!(c, '\u{feff}' | '\u{200b}')
        })
        .trim_end();
    if value.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']) && !SIGNED.is_match(value)
    {
        return Err(Error::Risk {
            kind: crate::RiskKind::CsvFormula,
            part: None,
        });
    }
    Ok(())
}

pub(super) fn read(
    input: Input<'_>,
    stage: Stage,
    record: Option<&Record>,
    plan: &mut Plan,
) -> Result<()> {
    let encoding = record
        .filter(|r| r.output == input.hash())
        .and_then(|r| r.csv)
        .or(input.policy.encoding);
    let (codec, source) = codec::decode(input.data, encoding)?;
    let cells = parse(&source)?;
    let rows = cells.last().ok_or(Error::Document)?.row;
    let selected = record.map_or(&input.policy.columns, |r| &r.columns);
    let mut sheet = Sheet {
        name: "CSV".into(),
        ..Default::default()
    };
    let first = cells
        .iter()
        .take_while(|c| c.row == 1)
        .filter(|c| !c.text.trim().is_empty());
    let unit_header = first
        .clone()
        .find(|c| (c.text.contains("单位：") || c.text.contains("单位:")) && c.text.contains('元'));
    let global = unit_header.map_or(Unit::One, |c| office::unit(&c.text));
    let header_row = if unit_header.is_some() && first.count() == 1 {
        2
    } else {
        1
    };
    let has_code = cells
        .iter()
        .take_while(|c| c.row <= header_row)
        .any(|c| c.row == header_row && security::code_header(&c.text));
    let mut fields = numeric::TableFields::default();
    for cell in cells {
        if let Err(error) = safe(&cell.text) {
            plan.risks.formulas += 1;
            if stage != Stage::Inspect {
                return Err(error);
            }
        }
        let col = sheet.columns.entry(cell.key.clone()).or_default();
        let value = cell.text.trim();
        if cell.row == header_row
            && !value.starts_with(|c: char| c.is_ascii_digit() || "+-.(（".contains(c))
        {
            // 长正文不得作为每行重复复制的列名。
            if value.len() <= 1024 {
                col.label = value.to_string();
            } else if selected
                .get("CSV")
                .is_some_and(|cols| cols.contains(&cell.key))
            {
                return Err(Error::Risk {
                    kind: crate::RiskKind::CsvHeader,
                    part: None,
                });
            }
        }
        let label = &col.label;
        let unit = if label.contains('元') || label.contains(['万', '亿', '千']) {
            office::unit(label)
        } else {
            global
        };
        let chosen = selected
            .get("CSV")
            .is_some_and(|cols| cols.contains(&cell.key));
        let mut block = Block {
            location: cell.location,
            in_table: true,
            unselected_column: !chosen,
            security: if cell.row > header_row {
                security::table_column(label, has_code)
            } else {
                None
            },
            ..Default::default()
        };
        if let Some(kind) = numeric::table_indicator(label, value) {
            fields.add(&cell.key, kind, plan.blocks.len());
        } else if !value.is_empty() && !value.contains(['\r', '\n']) {
            let hits = amount::detect(value, Context::ConfirmedColumn { unit, label })?;
            if let [hit] = hits.as_slice()
                && hit.range == (0..value.len())
            {
                col.count += 1;
                col.suggested |= office::suggested(label)
                    || numeric::money_cell(value)
                    || hit.anchor_reason.is_some();
                col.anchor_count += usize::from(hit.anchor_reason.is_some());
                if chosen
                    || hit.anchor_reason.is_some()
                    || (stage == Stage::Inspect && col.suggested)
                {
                    block.column = Some((unit, label.clone()));
                } else if stage == Stage::Inspect {
                    fields.defer_amount(&cell.key, plan.blocks.len(), unit);
                }
            }
        }
        block.text = cell.text;
        plan.blocks.push(block);
        plan.table.fields.push(cell.span);
    }
    let physical_columns = sheet.columns.len();
    fields.bind(&mut sheet, selected, &mut plan.blocks);
    if stage == Stage::Mask
        && selected.iter().any(|(name, cols)| {
            name != "CSV"
                || cols
                    .iter()
                    .any(|key| !sheet.columns.get(key).is_some_and(|c| c.count > 0))
        })
    {
        return Err(Error::Risk {
            kind: crate::RiskKind::CsvColumn,
            part: None,
        });
    }
    plan.risks.csv = Some(CsvInfo {
        delimiter: char::from(delimiter(&source)),
        encoding: codec.encoding,
        bom: codec.bom,
        rows,
        columns: physical_columns,
        has_header: sheet.columns.values().any(|c| !c.label.is_empty()),
    });
    plan.risks.sheets.push(sheet);
    plan.table.source = source;
    plan.codec = codec;
    Ok(())
}

impl Layout {
    pub fn write(&self, blocks: &[Block], codec: &codec::Codec) -> Result<Vec<u8>> {
        let sep = char::from(delimiter(&self.source));
        let mut edits = vec![];
        for (b, span) in blocks.iter().zip(&self.fields) {
            if b.edits.is_empty() {
                continue;
            }
            let mut text = b.result()?;
            safe(&text)?;
            if self.source[span.clone()].starts_with('"') || text.contains([sep, '"', '\r', '\n']) {
                text = format!("\"{}\"", text.replace('"', "\"\""));
            }
            edits.push((span.clone(), text));
        }
        codec.encode(&patch(&self.source, &edits)?)
    }
}
