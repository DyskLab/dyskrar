mod core;
mod gui;

use anyhow::{bail, Result};
use std::collections::HashSet;
use std::path::PathBuf;

const USAGE: &str = "dyskrar - pengarsip file sederhana

Pemakaian:
  dyskrar                          buka antarmuka grafis
  dyskrar <arsip>                  buka arsip di antarmuka grafis
  dyskrar a   <arsip> <file...> [-l 0-9]   buat arsip
  dyskrar add <arsip.zip> <file...>        tambah ke zip
  dyskrar l   <arsip>                      daftar isi
  dyskrar x   <arsip> [-o tujuan] [-p password] [entri...]   ekstrak
  dyskrar t   <arsip>                      uji integritas

Format: .zip .7z .rar (baca saja) .tar .tar.gz .tar.bz2 .tar.xz";

fn cli(args: Vec<String>) -> Result<()> {
    let cmd = args[0].as_str();
    let mut pos: Vec<String> = Vec::new();
    let (mut out, mut pass, mut level) = (".".to_string(), None, 6u32);
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => out = it.next().cloned().unwrap_or_default(),
            "-p" => pass = it.next().cloned(),
            "-l" => level = it.next().and_then(|v| v.parse().ok()).unwrap_or(6),
            _ => pos.push(a.clone()),
        }
    }
    if pos.is_empty() {
        bail!("Nama arsip belum diberikan.\n\n{USAGE}");
    }
    let arc = PathBuf::from(&pos[0]);
    let rest = &pos[1..];
    let mut log = |s: &str| println!("{s}");
    match cmd {
        "a" | "add" => {
            if rest.is_empty() {
                bail!("Tidak ada file untuk diarsipkan.");
            }
            let src: Vec<PathBuf> = rest.iter().map(PathBuf::from).collect();
            let n = core::create(&arc, &src, level, cmd == "add", &mut log)?;
            println!("Selesai: {n} entri -> {} ({})", arc.display(), core::human(std::fs::metadata(&arc)?.len()));
        }
        "l" => {
            let es = core::entries(&arc)?;
            println!("{:<10} {:<10} {:<16} Nama", "Ukuran", "Terkompr.", "Diubah");
            println!("{}", "-".repeat(60));
            let mut total = 0;
            for e in &es {
                let sz = if e.is_dir { String::new() } else { core::human(e.size) };
                let pk = e.packed.filter(|_| !e.is_dir).map(core::human).unwrap_or_default();
                println!("{sz:<10} {pk:<10} {:<16} {}", e.date, e.name);
                total += e.size;
            }
            println!("{}\n{} entri, total {}", "-".repeat(60), es.len(), core::human(total));
        }
        "x" => {
            let only: HashSet<String> = rest.iter().cloned().collect();
            let o = if only.is_empty() { None } else { Some(&only) };
            let n = core::extract(&arc, &PathBuf::from(&out), o, pass.as_deref(), &mut log)?;
            println!("Selesai: {n} entri -> {out}");
        }
        "t" => {
            core::test(&arc)?;
            println!("OK: {} tidak ada kesalahan", arc.display());
        }
        _ => bail!("Perintah tidak dikenal: {cmd}\n\n{USAGE}"),
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        None | Some("gui") => gui::run(args.get(1).map(PathBuf::from)).map_err(|e| anyhow::anyhow!("{e}")),
        Some("-h") | Some("--help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(c) if !["a", "add", "l", "x", "t"].contains(&c) && std::path::Path::new(c).exists() => {
            gui::run(Some(PathBuf::from(c))).map_err(|e| anyhow::anyhow!("{e}"))
        }
        Some(_) => cli(args),
    };
    if let Err(e) = res {
        eprintln!("dyskrar: {e:#}");
        std::process::exit(2);
    }
}
