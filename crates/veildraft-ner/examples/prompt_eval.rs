#[cfg(windows)]
fn working_set() -> std::io::Result<(usize, usize)> {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of_val(&counters) as u32;
    // SAFETY: 当前进程伪句柄有效，缓冲区独占且长度为该结构体的实际大小。
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((counters.WorkingSetSize, counters.PeakWorkingSetSize))
}

use std::{
    io::{self, BufRead},
    time::Instant,
};
use veildraft_core::ner::EntityModel;
use veildraft_ner::{LocalModel, Variant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let exe = std::env::current_exe()?.canonicalize()?;
    #[cfg(windows)]
    let (initial, _) = working_set()?;
    // 仅供本机评测器在加载权重前记录进程常驻内存。
    #[cfg(target_os = "macos")]
    if std::env::args().nth(1).as_deref() == Some("--measure") {
        eprintln!("ready");
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        if line != "\n" {
            return Err("缺少测速同步信号".into());
        }
    }
    let start = Instant::now();
    let variant = if std::env::args().any(|s| s == "--large") {
        Variant::Large
    } else {
        Variant::Lite
    };
    let directory = std::env::var_os("VEILDRAFT_TEST_NER")
        .map(std::path::PathBuf::from)
        .unwrap_or(exe.parent().ok_or("缺少程序目录")?.to_owned());
    let model = LocalModel::load(&directory, variant)?;
    let rescreen = std::env::args().any(|s| s == "--rescreen");
    let six = std::env::args().any(|s| s == "--six");
    eprintln!("cold {}", start.elapsed().as_secs_f64());
    let review = std::env::args().nth(1).as_deref() == Some("--review");
    let project = veildraft_core::model::Project::new("合成评测".into())?;
    let mut times = vec![];
    for line in io::stdin().lock().lines() {
        let text: String = serde_json::from_str(&line?)?;
        let start = Instant::now();
        if rescreen {
            let d = project.detect_with_model(&text, &model)?;
            let hits: Vec<_> = d
                .hits
                .iter()
                .map(|h| (h.start, h.end, h.kind, h.review))
                .collect();
            println!("{}", serde_json::to_string(&hits)?);
            continue;
        }
        if six {
            let mut rules = project.detect(&text);
            let spans = model.predict(&text, &|| false)?;
            let result = project.rescreen(&text, &mut rules, &model, spans)?;
            let found: Vec<_> = result
                .iter()
                .map(|i| (i.hit.start, i.hit.end, i.hit.kind, i.conflict))
                .collect();
            println!("{}", serde_json::to_string(&found)?);
            continue;
        }
        let hints = model.suggest(&text)?;
        times.push(start.elapsed().as_secs_f64());
        let spans: Vec<_> = hints.iter().map(|h| [h.range.start, h.range.end]).collect();
        if review {
            let detection = project.detect(&text);
            let extra = project.review_hints(&text, &detection, hints)?;
            let found: Vec<_> = extra.iter().map(|h| [h.start, h.end]).collect();
            println!("{}", serde_json::to_string(&(spans, found))?);
        } else {
            println!("{}", serde_json::to_string(&spans)?);
        }
    }
    if times.len() == 20 {
        times.sort_by(f64::total_cmp);
        eprintln!("p95 {} total {}", times[18], times.iter().sum::<f64>());
        #[cfg(windows)]
        {
            let (_, peak) = working_set()?;
            eprintln!(
                "initial {initial} peak {peak} delta {}",
                peak.saturating_sub(initial)
            );
        }
    }
    Ok(())
}
