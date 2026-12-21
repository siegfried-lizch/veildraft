// 一行一例。尖括号给代码，花括号给简称，未标记的字节均不应识别。
pub(super) fn parse(row: &str) -> (String, Vec<(usize, usize, &'static str)>) {
    let row = row.replace("\\n", "\n").replace("\\t", "\t");
    let mut tail = row.as_str();
    let mut text = String::new();
    let mut gold = vec![];
    while let Some(pos) = tail.find(['<', '{']) {
        text.push_str(&tail[..pos]);
        let (end, kind) = if tail[pos..].starts_with('<') {
            ('>', "security")
        } else {
            ('}', "security_name")
        };
        let (value, rest) = tail[pos + 1..].split_once(end).unwrap();
        let start = text.len();
        text.push_str(value);
        gold.push((start, text.len(), kind));
        tail = rest;
    }
    text.push_str(tail);
    (text, gold)
}
