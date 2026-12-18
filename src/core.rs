//! Inti dyskrar: buat, daftar, ekstrak, dan uji arsip.
use anyhow::{anyhow, bail, Context, Result};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    SevenZ,
    Rar,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub packed: Option<u64>,
    pub date: String,
    pub is_dir: bool,
}

pub fn detect(p: &Path) -> Result<Kind> {
    let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    let ends = |e: &[&str]| e.iter().any(|x| n.ends_with(x));
    Ok(if ends(&[".zip"]) {
        Kind::Zip
    } else if ends(&[".tar.gz", ".tgz"]) {
        Kind::TarGz
    } else if ends(&[".tar.bz2", ".tbz2"]) {
        Kind::TarBz2
    } else if ends(&[".tar.xz", ".txz"]) {
        Kind::TarXz
    } else if ends(&[".7z"]) {
        Kind::SevenZ
    } else if ends(&[".rar"]) {
        Kind::Rar
    } else if ends(&[".tar"]) {
        Kind::Tar
    } else {
        bail!("Format tidak dikenal: {} (dukung: .zip .tar .tar.gz .tar.bz2 .tar.xz .7z .rar)", p.display())
    })
}

pub fn human(n: u64) -> String {
    let mut v = n as f64;
    for u in ["B", "KB", "MB", "GB"] {
        if v < 1024.0 {
            return if u == "B" { format!("{n} B") } else { format!("{v:.1} {u}") };
        }
        v /= 1024.0;
    }
    format!("{v:.1} TB")
}

fn fmt_unix(secs: u64) -> String {
    let (y, m, d, h, mi, _) = civil(secs);
    format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}")
}

/// Detik Unix -> (tahun, bulan, hari, jam, menit, detik) UTC.
fn civil(secs: u64) -> (i64, i64, i64, u64, u64, u64) {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

fn open_tar(path: &Path, kind: Kind) -> Result<tar::Archive<Box<dyn Read>>> {
    let f = BufReader::new(File::open(path).with_context(|| format!("Tidak bisa membuka {}", path.display()))?);
    let r: Box<dyn Read> = match kind {
        Kind::Tar => Box::new(f),
        Kind::TarGz => Box::new(flate2::read::GzDecoder::new(f)),
        Kind::TarBz2 => Box::new(bzip2::read::BzDecoder::new(f)),
        Kind::TarXz => Box::new(xz2::read::XzDecoder::new(f)),
        _ => unreachable!(),
    };
    Ok(tar::Archive::new(r))
}

fn dos_time(t: u32) -> String {
    let (d, tm) = (t >> 16, t & 0xffff);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", 1980 + (d >> 9), (d >> 5) & 15, d & 31, tm >> 11, (tm >> 5) & 63)
}

fn nt_time(t: sevenz_rust2::NtTime) -> String {
    let unix = (u64::from(t) / 10_000_000).saturating_sub(11_644_473_600);
    fmt_unix(unix)
}

fn sz_password(p: Option<&str>) -> sevenz_rust2::Password {
    match p.filter(|p| !p.is_empty()) {
        Some(p) => sevenz_rust2::Password::new(p),
        None => sevenz_rust2::Password::empty(),
    }
}

fn unsafe_name(name: &str) -> bool {
    let p = Path::new(name);
    p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_)))
}

fn open_zip(path: &Path) -> Result<ZipArchive<BufReader<File>>> {
    let f = File::open(path).with_context(|| format!("Tidak bisa membuka {}", path.display()))?;
    Ok(ZipArchive::new(BufReader::new(f))?)
}

pub fn entries(path: &Path) -> Result<Vec<Entry>> {
    let kind = detect(path)?;
    let mut out = Vec::new();
    if kind == Kind::Zip {
        let mut z = open_zip(path)?;
        for i in 0..z.len() {
            let f = z.by_index_raw(i)?;
            let date = f
                .last_modified()
                .map(|d| format!("{:04}-{:02}-{:02} {:02}:{:02}", d.year(), d.month(), d.day(), d.hour(), d.minute()))
                .unwrap_or_default();
            out.push(Entry {
                name: f.name().map(|c| c.into_owned()).unwrap_or_default(),
                size: f.size(),
                packed: Some(f.compressed_size()),
                date,
                is_dir: f.is_dir(),
            });
        }
    } else if kind == Kind::SevenZ {
        let r = sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty())
            .map_err(|e| anyhow!("Tidak bisa membuka 7z: {e}"))?;
        for e in r.archive().files.iter() {
            out.push(Entry {
                name: e.name().to_string(),
                size: e.size(),
                packed: None,
                date: if e.has_last_modified_date { nt_time(e.last_modified_date()) } else { String::new() },
                is_dir: e.is_directory(),
            });
        }
    } else if kind == Kind::Rar {
        let ar = unrar::Archive::new(path).open_for_listing().map_err(|e| anyhow!("Tidak bisa membuka rar: {e}"))?;
        for h in ar {
            let h = h.map_err(|e| anyhow!("{e}"))?;
            out.push(Entry {
                name: h.filename.to_string_lossy().replace('\\', "/"),
                size: h.unpacked_size,
                packed: None,
                date: dos_time(h.file_time),
                is_dir: h.is_directory(),
            });
        }
    } else {
        let mut a = open_tar(path, kind)?;
        for e in a.entries()? {
            let e = e?;
            out.push(Entry {
                name: e.path()?.to_string_lossy().into_owned(),
                size: e.header().size()?,
                packed: None,
                date: fmt_unix(e.header().mtime().unwrap_or(0)),
                is_dir: e.header().entry_type().is_dir(),
            });
        }
    }
    Ok(out)
}

fn walk(path: &Path, name: String, out: &mut Vec<(PathBuf, String)>) -> Result<()> {
    let md = fs::symlink_metadata(path).with_context(|| format!("Tidak ditemukan: {}", path.display()))?;
    if md.file_type().is_symlink() {
        return Ok(()); // symlink dilewati
    }
    out.push((path.to_path_buf(), name.clone()));
    if md.is_dir() {
        let mut kids: Vec<_> = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
        kids.sort_by_key(|k| k.file_name());
        for k in kids {
            walk(&k.path(), format!("{}/{}", name, k.file_name().to_string_lossy()), out)?;
        }
    }
    Ok(())
}

fn collect(sources: &[PathBuf], archive: &Path) -> Result<Vec<(PathBuf, String)>> {
    let me = std::path::absolute(archive)?;
    let mut items = Vec::new();
    for s in sources {
        let name = s
            .file_name()
            .ok_or_else(|| anyhow!("Nama tidak valid: {}", s.display()))?
            .to_string_lossy()
            .into_owned();
        walk(s, name, &mut items)?;
    }
    items.retain(|(p, _)| std::path::absolute(p).map(|a| a != me).unwrap_or(true));
    Ok(items)
}

fn build_tar<W: Write>(w: W, items: &[(PathBuf, String)], log: &mut dyn FnMut(&str)) -> Result<W> {
    let mut b = tar::Builder::new(w);
    for (p, n) in items {
        if p.is_dir() {
            b.append_dir(n, p)?;
        } else {
            b.append_path_with_name(p, n)?;
        }
        log(&format!("tambah: {n}"));
    }
    Ok(b.into_inner()?)
}

/// Buat arsip baru (atau tambah ke .zip bila `append`). Mengembalikan jumlah entri.
pub fn create(archive: &Path, sources: &[PathBuf], level: u32, append: bool, log: &mut dyn FnMut(&str)) -> Result<usize> {
    let kind = detect(archive)?;
    let items = collect(sources, archive)?;
    let level = level.min(9);
    if append && kind != Kind::Zip {
        bail!("Tambah ke arsip yang sudah ada hanya didukung untuk .zip");
    }
    match kind {
        Kind::Rar => bail!("Membuat arsip .rar tidak didukung (format RAR proprietary). Gunakan .7z atau .zip."),
        Kind::SevenZ => {
            let mut w = sevenz_rust2::ArchiveWriter::create(archive).map_err(|e| anyhow!("{e}"))?;
            for (p, n) in &items {
                let entry = sevenz_rust2::ArchiveEntry::from_path(p, n.clone());
                if p.is_dir() {
                    w.push_archive_entry::<&[u8]>(entry, None).map_err(|e| anyhow!("{e}"))?;
                } else {
                    w.push_archive_entry(entry, Some(BufReader::new(File::open(p)?))).map_err(|e| anyhow!("{e}"))?;
                }
                log(&format!("tambah: {n}"));
            }
            w.finish().map_err(|e| anyhow!("{e}"))?;
        }
        Kind::Zip => {
            let mut existing: HashSet<String> = HashSet::new();
            let mut zw = if append && archive.exists() {
                existing = entries(archive)?.into_iter().map(|e| e.name).collect();
                let f = OpenOptions::new().read(true).write(true).open(archive)?;
                ZipWriter::new_append(f)?
            } else {
                ZipWriter::new(File::create(archive)?)
            };
            let base = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(level as i64));
            for (p, n) in &items {
                let is_dir = p.is_dir();
                let key = if is_dir { format!("{n}/") } else { n.clone() };
                if existing.contains(&key) {
                    log(&format!("lewati (sudah ada): {n}"));
                    continue;
                }
                #[allow(unused_mut)]
                let mut opts = base;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    opts = opts.unix_permissions(fs::metadata(p)?.permissions().mode() & 0o7777);
                }
                if let Ok(t) = fs::metadata(p).and_then(|m| m.modified()) {
                    let secs = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                    let (y, mo, d, h, mi, se) = civil(secs);
                    if let Ok(dt) = zip::DateTime::from_date_and_time(y as u16, mo as u8, d as u8, h as u8, mi as u8, se as u8) {
                        opts = opts.last_modified_time(dt);
                    }
                }
                if is_dir {
                    zw.add_directory(n, opts)?;
                } else {
                    zw.start_file(n, opts)?;
                    io::copy(&mut BufReader::new(File::open(p)?), &mut zw)?;
                }
                log(&format!("tambah: {n}"));
            }
            zw.finish()?;
        }
        Kind::Tar => {
            build_tar(BufWriter::new(File::create(archive)?), &items, log)?.flush()?;
        }
        Kind::TarGz => {
            let w = flate2::write::GzEncoder::new(BufWriter::new(File::create(archive)?), flate2::Compression::new(level));
            build_tar(w, &items, log)?.finish()?.flush()?;
        }
        Kind::TarBz2 => {
            let w = bzip2::write::BzEncoder::new(BufWriter::new(File::create(archive)?), bzip2::Compression::new(level.max(1)));
            build_tar(w, &items, log)?.finish()?.flush()?;
        }
        Kind::TarXz => {
            let w = xz2::write::XzEncoder::new(BufWriter::new(File::create(archive)?), level);
            build_tar(w, &items, log)?.finish()?.flush()?;
        }
    }
    Ok(items.len())
}

/// Ekstrak ke `dest`. `only` = nama entri tertentu (None = semua).
pub fn extract(
    archive: &Path,
    dest: &Path,
    only: Option<&HashSet<String>>,
    password: Option<&str>,
    log: &mut dyn FnMut(&str),
) -> Result<usize> {
    let kind = detect(archive)?;
    fs::create_dir_all(dest)?;
    let mut count = 0;
    if kind == Kind::SevenZ {
        let src = BufReader::new(File::open(archive)?);
        let mut seen = 0usize;
        sevenz_rust2::decompress_with_extract_fn_and_password(src, dest, sz_password(password), |e, r, out| {
            if only.is_some_and(|o| !o.contains(e.name())) {
                return Ok(true);
            }
            let ok = sevenz_rust2::default_entry_extract_fn(e, r, out)?;
            log(&format!("ekstrak: {}", e.name()));
            seen += 1;
            Ok(ok)
        })
        .map_err(|e| anyhow!("{e} (password salah?)"))?;
        count = seen;
    } else if kind == Kind::Rar {
        let pw = password.unwrap_or("").to_string();
        let mut ar = if pw.is_empty() { unrar::Archive::new(archive) } else { unrar::Archive::with_password(archive, &pw) }
            .open_for_processing()
            .map_err(|e| anyhow!("{e}"))?;
        while let Some(h) = ar.read_header().map_err(|e| anyhow!("{e}"))? {
            let name = h.entry().filename.to_string_lossy().replace('\\', "/");
            if unsafe_name(&name) {
                bail!("Entri berbahaya (keluar dari folder tujuan): {name}");
            }
            if only.is_some_and(|o| !o.contains(&name)) {
                ar = h.skip().map_err(|e| anyhow!("{e}"))?;
                continue;
            }
            ar = h.extract_with_base(dest).map_err(|e| anyhow!("{name}: {e} (password salah?)"))?;
            log(&format!("ekstrak: {name}"));
            count += 1;
        }
    } else if kind == Kind::Zip {
        let mut z = open_zip(archive)?;
        for i in 0..z.len() {
            let name = z.by_index_raw(i)?.name().map(|c| c.into_owned()).unwrap_or_default();
            if only.is_some_and(|o| !o.contains(&name)) {
                continue;
            }
            let mut f = match password.filter(|p| !p.is_empty()) {
                Some(p) => z.by_index_decrypt(i, p.as_bytes()).map_err(|e| anyhow!("{name}: {e} (password salah?)"))?,
                None => z.by_index(i).map_err(|e| anyhow!("{name}: {e} (butuh password?)"))?,
            };
            let rel = f.enclosed_name().ok_or_else(|| anyhow!("Entri berbahaya (keluar dari folder tujuan): {name}"))?;
            let out = dest.join(rel);
            if f.is_dir() {
                fs::create_dir_all(&out)?;
            } else {
                if let Some(parent) = out.parent() {
                    fs::create_dir_all(parent)?;
                }
                io::copy(&mut f, &mut BufWriter::new(File::create(&out)?))
                    .map_err(|e| anyhow!("{name}: {e} (password salah?)"))?;
                #[cfg(unix)]
                if let Some(mode) = f.unix_mode() {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&out, fs::Permissions::from_mode(mode & 0o7777))?;
                }
            }
            log(&format!("ekstrak: {name}"));
            count += 1;
        }
    } else {
        let mut a = open_tar(archive, kind)?;
        for e in a.entries()? {
            let mut e = e?;
            let name = e.path()?.to_string_lossy().into_owned();
            if only.is_some_and(|o| !o.contains(&name)) {
                continue;
            }
            let t = e.header().entry_type();
            if t.is_character_special() || t.is_block_special() {
                continue;
            }
            if !e.unpack_in(dest)? {
                bail!("Entri berbahaya (keluar dari folder tujuan): {name}");
            }
            log(&format!("ekstrak: {name}"));
            count += 1;
        }
    }
    Ok(count)
}

/// Uji integritas: baca semua data dan periksa checksum.
pub fn test(archive: &Path) -> Result<()> {
    let kind = detect(archive)?;
    if kind == Kind::SevenZ {
        let mut r = sevenz_rust2::ArchiveReader::open(archive, sevenz_rust2::Password::empty()).map_err(|e| anyhow!("{e}"))?;
        r.for_each_entries(|_, rd| {
            io::copy(rd, &mut io::sink())?;
            Ok(true)
        })
        .map_err(|e| anyhow!("{e}"))?;
    } else if kind == Kind::Rar {
        let mut ar = unrar::Archive::new(archive).open_for_processing().map_err(|e| anyhow!("{e}"))?;
        while let Some(h) = ar.read_header().map_err(|e| anyhow!("{e}"))? {
            let n = h.entry().filename.display().to_string();
            ar = h.test().map_err(|e| anyhow!("{n}: {e}"))?;
        }
    } else if kind == Kind::Zip {
        let mut z = open_zip(archive)?;
        for i in 0..z.len() {
            let f = z.by_index_raw(i)?;
            if f.encrypted() {
                continue; // tidak bisa diuji tanpa password
            }
            drop(f);
            let mut f = z.by_index(i)?;
            let name = f.name().map(|c| c.into_owned()).unwrap_or_default();
            io::copy(&mut f, &mut io::sink()).map_err(|e| anyhow!("{name}: {e}"))?;
        }
    } else {
        let mut a = open_tar(archive, kind)?;
        for e in a.entries()? {
            io::copy(&mut e?, &mut io::sink())?;
        }
    }
    Ok(())
}
