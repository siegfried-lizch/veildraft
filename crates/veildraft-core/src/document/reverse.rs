//! 精确回传才使用逆补丁。压缩流未变的媒体等直接取自回传件，
//! 映射本只需保存原件的目录、局部头和无法复用的字节。
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Cursor;
use zip::ZipArchive;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Archive(Vec<Chunk>);
#[derive(Clone, Serialize, Deserialize)]
enum Chunk {
    Original(String),
    Copy(Range<usize>),
}

fn streams(bytes: &[u8]) -> Result<BTreeMap<String, Range<usize>>> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Error::Document)?;
    let mut entries = BTreeMap::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|_| Error::Document)?;
        let start = f.data_start().ok_or(Error::Document)?;
        let end = start
            .checked_add(f.compressed_size())
            .ok_or(Error::Document)?;
        if end > bytes.len() as u64 {
            return Err(Error::Document);
        }
        entries.insert(
            f.name().map_err(|_| Error::Document)?.into_owned(),
            start as usize..end as usize,
        );
    }
    Ok(entries)
}

impl Archive {
    pub fn capture(original: &[u8], output: &[u8]) -> Result<Self> {
        let current = streams(output)?;
        let mut sources: Vec<_> = streams(original)?.into_iter().collect();
        sources.sort_by_key(|(_, span)| span.start);
        let mut chunks = Vec::new();
        let mut cursor = 0;
        for (name, span) in sources {
            if let Some(other) = current.get(&name)
                && !span.is_empty()
                && original[span.clone()] == output[other.clone()]
            {
                let header = original.get(cursor..span.start).ok_or(Error::Document)?;
                chunks.push(Chunk::Original(STANDARD.encode(header)));
                chunks.push(Chunk::Copy(other.clone()));
                cursor = span.end;
            }
        }
        chunks.push(Chunk::Original(STANDARD.encode(&original[cursor..])));
        Ok(Self(chunks))
    }

    pub fn restore(&self, data: &[u8], fingerprint: Fingerprint) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for chunk in &self.0 {
            match chunk {
                Chunk::Original(s) => STANDARD
                    .decode_vec(s, &mut out)
                    .map_err(|_| Error::Invalid)?,
                Chunk::Copy(r) => out.extend_from_slice(data.get(r.clone()).ok_or(Error::Invalid)?),
            }
            if out.len() > 128 << 20 {
                return Err(Error::Document);
            }
        }
        if Fingerprint::from(Sha256::digest(&out)) != fingerprint {
            return Err(Error::Invalid);
        }
        Ok(out)
    }
}
