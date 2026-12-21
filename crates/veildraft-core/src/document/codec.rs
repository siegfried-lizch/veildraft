use super::*;
use encoding_rs::GB18030;
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    Gb18030,
}
#[derive(Default)]
pub(super) struct Codec {
    pub(super) encoding: Encoding,
    pub(super) bom: bool,
}
impl Codec {
    pub fn encode(&self, text: &str) -> Result<Vec<u8>> {
        use Encoding::*;
        let mut out = vec![];
        match self.encoding {
            Utf8 => {
                if self.bom {
                    out.extend(b"\xef\xbb\xbf")
                }
                out.extend(text.as_bytes());
            }
            Utf16Le | Utf16Be => {
                for word in self
                    .bom
                    .then_some(0xfeff)
                    .into_iter()
                    .chain(text.encode_utf16())
                {
                    out.extend(if self.encoding == Utf16Le {
                        word.to_le_bytes()
                    } else {
                        word.to_be_bytes()
                    })
                }
            }
            Gb18030 => {
                let (data, _, bad) = GB18030.encode(text);
                if bad {
                    return Err(Error::Document);
                }
                out = data.into_owned();
            }
        }
        Ok(out)
    }
}
pub(super) fn decode(data: &[u8], hint: Option<Encoding>) -> Result<(Codec, String)> {
    use Encoding::*;
    let (encoding, n) = if data.starts_with(b"\xef\xbb\xbf") {
        (Utf8, 3)
    } else if data.starts_with(b"\xff\xfe") {
        (Utf16Le, 2)
    } else if data.starts_with(b"\xfe\xff") {
        (Utf16Be, 2)
    } else if let Some(e) = hint {
        (e, 0)
    } else if data.contains(&0) {
        let pairs = data.as_chunks::<2>().0.iter();
        let le = pairs.clone().filter(|p| p[1] == 0).count();
        let be = pairs.filter(|p| p[0] == 0).count();
        if le == be {
            return Err(Error::Document);
        }
        (if le > be { Utf16Le } else { Utf16Be }, 0)
    } else if std::str::from_utf8(data).is_ok() {
        (Utf8, 0)
    } else {
        (Gb18030, 0)
    };
    let codec = Codec {
        encoding,
        bom: n != 0,
    };
    let enc = match encoding {
        Utf8 => encoding_rs::UTF_8,
        Utf16Le => encoding_rs::UTF_16LE,
        Utf16Be => encoding_rs::UTF_16BE,
        Gb18030 => GB18030,
    };
    let text = enc
        .decode_without_bom_handling_and_without_replacement(&data[n..])
        .ok_or(Error::Document)?
        .into_owned();
    if text.contains('\0')
        || text.starts_with("PK\u{3}\u{4}")
        || text.starts_with("%PDF-")
        || codec.encode(&text)? != data
    {
        return Err(Error::Document);
    }
    Ok((codec, text))
}
