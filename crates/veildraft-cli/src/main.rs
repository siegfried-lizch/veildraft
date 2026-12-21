#![forbid(unsafe_code)]

mod document;
use serde::Deserialize;
use std::{
    env,
    ffi::OsStr,
    fs,
    io::{self, IsTerminal},
    path::{Path, PathBuf},
    process::ExitCode,
};
use veildraft_core::{
    Error, Result,
    model::{Form, GlobalRules, Kind, Project},
    storage,
    vault::{ExposeSecret, SecretString, Vault},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seed {
    name: String,
    entities: Vec<Card>,
    #[serde(default)]
    rules: GlobalRules,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    kind: Kind,
    full: String,
    #[serde(default)]
    aliases: Vec<(Form, String)>,
}

fn password() -> Result<SecretString> {
    let value = if io::stdin().is_terminal() {
        rpassword::prompt_password("主口令或恢复码：")?
    } else {
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        while line.ends_with(['\n', '\r']) {
            line.pop();
        }
        line
    };
    if value.trim().is_empty() {
        return Err(Error::Invalid);
    }
    Ok(value.into())
}

fn path(arg: &OsStr) -> Result<PathBuf> {
    let exe = env::current_exe()?;
    let Some(base) = storage::portable_data(storage::launch_dir(&exe)?)? else {
        return Ok(PathBuf::from(arg));
    };
    let name = Path::new(arg);
    if name.file_name() != Some(arg) {
        return Err(Error::Invalid);
    }
    Ok(base.join(name))
}

fn open(arg: &OsStr) -> Result<Vault> {
    let dir = path(arg)?;
    let pass = password()?;
    if pass.expose_secret().starts_with("AGE-SECRET-KEY-") {
        Vault::recover(&dir, pass)
    } else {
        Vault::open(&dir, pass)
    }
}

fn run(
    cmd: &str,
    args: &[std::ffi::OsString],
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    if cmd.starts_with("doc-") {
        document::run(cmd, args)?;
        return Ok(());
    }
    match cmd {
        "self-check" => {
            if !veildraft_core::self_check() {
                return Err(Error::Invalid.into());
            }
            println!("合成样例往返通过");
        }
        "init" => {
            if !io::stdout().is_terminal() {
                return Err("请在终端直接初始化项目，禁止重定向恢复码".into());
            }
            let seed: Seed =
                serde_json::from_slice(&fs::read(&args[1])?).map_err(|_| Error::Invalid)?;
            let mut p = Project::new(seed.name)?;
            for card in seed.entities {
                p.add(card.kind, card.full, card.aliases)?;
            }
            p.apply_rules(&seed.rules)?;
            let pass = password()?;
            if pass.expose_secret().starts_with("AGE-SECRET-KEY-") {
                return Err(Error::Invalid.into());
            }
            let (_, code) = Vault::create(&path(&args[0])?, p, pass)?;
            println!("请立即抄录恢复码，仅显示一次。\n{}", code.expose_secret());
        }
        "compare" => {
            if fs::read(&args[0])? != fs::read(&args[1])? {
                return Err("文件内容不同".into());
            }
            println!("逐字节一致");
        }
        "scan" => {
            let vault = open(&args[0])?;
            vault.project().check_residue(&fs::read(&args[1])?)?;
            println!("映射原文残留为零");
        }
        "mask" | "restore" => {
            let output = Path::new(&args[2]);
            if output.try_exists()? {
                return Err("输出文件已存在，拒绝覆盖".into());
            }
            let mut vault = open(&args[0])?;
            let input = fs::read(&args[1])?;
            let result = if cmd == "mask" {
                vault.project_mut().mask(&input)?
            } else {
                vault.project_mut().restore(&input)?
            };
            // 映射未安全写入时绝不发布结果。
            vault.save()?;
            storage::write_new(output, &result)?;
        }
        _ => return Err(Error::Invalid.into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let cmd = args.first().and_then(|s| s.to_str()).unwrap_or_default();
    match (cmd, args.len()) {
        ("doc-inspect" | "doc-scan", 3..) | ("doc-mask" | "doc-restore", 4..) => {}
        ("self-check", 1) | ("compare" | "scan" | "init", 3) | ("mask" | "restore", 4) => {}
        _ => {
            eprintln!(
                "用法：veildraft-cli self-check | init 新项目目录 合成词表.json | mask/restore 项目 输入 输出 | compare 文件1 文件2 | scan 项目 输入 | doc-inspect/doc-scan 项目 输入 | doc-mask/doc-restore 项目 输入 输出 [选项]，doc-mask 可重复指定 --region=地区原文，CSV 金额列用 --column=CSV!B，PPTX 图片用 --remove-images 或 --keep-images-confirmed"
            );
            return ExitCode::from(2);
        }
    }
    match run(cmd, &args[1..]) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
