//! `cb-pack`: makes the launcher people are sent, `cb-launcher.exe` with the
//! client and CheatBreaker's resources appended to it.
//!
//! ```text
//! cb-pack --launcher target\release\cb-launcher.exe
//!         --client target\release\mc-client.exe
//!         --resources ..\Tellinq-CB-1.7.10\src\main\resources
//!         [--jar %APPDATA%\.minecraft\versions\1.7.10\1.7.10.jar]
//!         --out "dist\CheatBreaker Launcher.exe"
//! ```
//!
//! The resources carried are the reference tree's files that Mojang's 1.7.10
//! jar does not have, or has with other contents (not counting line
//! endings): CheatBreaker's own, and the vanilla files it changed. The jar
//! is only read to compare against; the launcher fetches it from Mojang.

use mc_launcher::install::{Game, is_carried, walk};
use mc_launcher::payload::{self, Payload, Writer};
use mc_launcher::sha1_hex;
use mc_launcher::zip::Zip;
use serde_json::json;
use std::collections::HashMap;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct Args {
    launcher: PathBuf,
    client: PathBuf,
    resources: PathBuf,
    jar: PathBuf,
    out: PathBuf,
}

fn parse() -> Result<Args, String> {
    let mut launcher = None;
    let mut client = None;
    let mut resources = None;
    let mut out = None;
    let mut jar = std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join(".minecraft/versions/1.7.10/1.7.10.jar"));
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || {
            args.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{a} needs a value"))
        };
        match a.as_str() {
            "--launcher" => launcher = Some(val()?),
            "--client" => client = Some(val()?),
            "--resources" => resources = Some(val()?),
            "--jar" => jar = Some(val()?),
            "--out" => out = Some(val()?),
            _ => return Err(format!("unknown argument `{a}`\n{USAGE}")),
        }
    }
    let need =
        |v: Option<PathBuf>, name: &str| v.ok_or_else(|| format!("{name} is missing\n{USAGE}"));
    Ok(Args {
        launcher: need(launcher, "--launcher")?,
        client: need(client, "--client")?,
        resources: need(resources, "--resources")?,
        jar: need(jar, "--jar")?,
        out: need(out, "--out")?,
    })
}

const USAGE: &str = "usage: cb-pack --launcher <cb-launcher.exe> --client <mc-client.exe> \
                     --resources <src/main/resources> [--jar <1.7.10.jar>] --out <file.exe>";

/// Text files whose line endings the reference tree may have changed.
fn is_text(path: &str) -> bool {
    [
        ".json",
        ".lang",
        ".fsh",
        ".vsh",
        ".txt",
        ".mcmeta",
        ".properties",
        ".cfg",
    ]
    .iter()
    .any(|ext| path.ends_with(ext))
}

fn same(path: &str, a: &[u8], b: &[u8]) -> bool {
    a == b
        || (is_text(path)
            && a.iter()
                .filter(|&&c| c != b'\r')
                .eq(b.iter().filter(|&&c| c != b'\r')))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(args: Args) -> Result<(), String> {
    let jar = read(&args.jar)?;
    if sha1_hex(&jar) != Game::v1_7_10().jar.sha1 {
        return Err(format!(
            "{} is not Minecraft 1.7.10's jar",
            args.jar.display()
        ));
    }
    let zip = Zip::parse(&jar).map_err(|e| e.to_string())?;
    let mut vanilla: HashMap<String, Vec<u8>> = HashMap::new();
    for e in &zip.entries {
        if !e.is_dir() && (e.name.starts_with("assets/") || e.name == "pack.png") {
            vanilla.insert(e.name.clone(), zip.read(e).map_err(|e| e.to_string())?);
        }
    }

    let mut paths: Vec<String> = walk(&args.resources.join("assets"))
        .into_iter()
        .map(|p| format!("assets/{p}"))
        .filter(|p| is_carried(p))
        .collect();
    if args.resources.join("pack.png").is_file() {
        paths.push("pack.png".into());
    }
    if paths.is_empty() {
        return Err(format!("no resources under {}", args.resources.display()));
    }
    let mut carried = Vec::new();
    let mut identical = 0;
    for p in paths {
        let data = read(&args.resources.join(&p))?;
        match vanilla.get(&p) {
            Some(v) if same(&p, v, &data) => identical += 1,
            _ => carried.push((p, data)),
        }
    }

    let launcher = read(&args.launcher)?;
    if Payload::open(&args.launcher)
        .map_err(|e| e.to_string())?
        .is_some()
    {
        return Err(format!("{} already carries files", args.launcher.display()));
    }
    let client = read(&args.client)?;
    if let Some(dir) = args.out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let part = args.out.with_extension("part");
    let file = std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    let mut out = BufWriter::new(file);
    let io = |e: std::io::Error| e.to_string();
    out.write_all(&launcher).map_err(io)?;
    let mut w = Writer::new(out);
    w.add(payload::CLIENT, &client).map_err(io)?;
    let mut list = String::new();
    for (p, data) in &carried {
        w.add(&format!("{}{p}", payload::RESOURCES), data)
            .map_err(io)?;
        list.push_str(&format!("{p} {}\n", sha1_hex(data)));
    }
    let carried_bytes: usize = carried.iter().map(|(_, d)| d.len()).sum();
    let packed_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    w.finish(json!({
        "resources": sha1_hex(list.as_bytes()),
        "client": sha1_hex(&client),
        "packedAt": packed_at,
    }))
    .map_err(io)?
    .into_inner()
    .map_err(|e| e.to_string())?;
    std::fs::rename(&part, &args.out).map_err(|e| format!("{}: {e}", args.out.display()))?;

    let size = std::fs::metadata(&args.out).map_or(0, |m| m.len());
    let mb = |b: f64| b / (1024.0 * 1024.0);
    println!(
        "{}: {:.1} MB (launcher {:.1} MB, client {:.1} MB, {} CheatBreaker resources {:.1} MB; \
         {identical} files left to Mojang's jar)",
        args.out.display(),
        mb(size as f64),
        mb(launcher.len() as f64),
        mb(client.len() as f64),
        carried.len(),
        mb(carried_bytes as f64),
    );
    Ok(())
}

fn main() -> ExitCode {
    match parse().and_then(run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cb-pack: {e}");
            ExitCode::FAILURE
        }
    }
}
