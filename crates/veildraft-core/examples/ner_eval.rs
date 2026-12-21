use serde_json::json;
use std::io::{self, BufRead};
use std::time::Instant;
use veildraft_core::ner::recognize;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let with_mask = std::env::args().any(|s| s == "--mask");
    let review = std::env::args().any(|s| s == "--count-natural-hints");
    for line in io::stdin().lock().lines() {
        let text: String = serde_json::from_str(&line?)?;
        let start = Instant::now();
        let hits = recognize(&text);
        let ns = start.elapsed().as_nanos() as u64;
        let spans: Vec<_> = hits
            .iter()
            .map(|h| json!([h.start, h.end, h.kind, h.review]))
            .collect();
        let mut row = json!({"ns": ns, "spans": spans});
        if review {
            let p = veildraft_core::model::Project::new("评测".into())?;
            let detection = p.detect(&text);
            row["naturalHints"] = json!(p.natural_hints(&[(&text, &detection)]).len());
        }
        if with_mask {
            row["replaced"] =
                json!(veildraft_core::model::Project::evaluation_replacements(&text).ok());
        }
        println!("{row}");
    }
    Ok(())
}
