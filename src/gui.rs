use crate::core::{self, Entry};
use eframe::egui;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

enum Msg {
    Loaded(PathBuf, Vec<Entry>, String),
    Info(String),
    Err(String),
}

struct App {
    archive: Option<PathBuf>,
    entries: Vec<Entry>,
    selected: HashSet<String>,
    anchor: Option<usize>,
    filter: String,
    password: String,
    level: u32,
    status: String,
    is_err: bool,
    busy: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

pub fn run(initial: Option<PathBuf>) -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default().with_inner_size([860.0, 540.0]).with_drag_and_drop(true);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png")) {
        viewport = viewport.with_icon(icon);
    }
    let opts = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "dyskrar",
        opts,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            let (tx, rx) = channel();
            let mut app = App {
                archive: None,
                entries: vec![],
                selected: HashSet::new(),
                anchor: None,
                filter: String::new(),
                password: String::new(),
                level: 6,
                status: "Buka atau buat arsip. Anda juga bisa seret file arsip ke jendela ini.".into(),
                is_err: false,
                busy: false,
                tx,
                rx,
            };
            if let Some(p) = initial.clone() {
                app.open(&cc.egui_ctx, p);
            }
            Ok(Box::new(app))
        }),
    )
}

impl App {
    fn spawn<F>(&mut self, ctx: &egui::Context, f: F)
    where
        F: FnOnce() -> anyhow::Result<Msg> + Send + 'static,
    {
        self.busy = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let m = f().unwrap_or_else(|e| Msg::Err(format!("{e:#}")));
            let _ = tx.send(m);
            ctx.request_repaint();
        });
    }

    fn open(&mut self, ctx: &egui::Context, p: PathBuf) {
        self.spawn(ctx, move || {
            let es = core::entries(&p)?;
            let n = es.len();
            Ok(Msg::Loaded(p, es, format!("{n} entri")))
        });
    }

    fn create(&mut self, ctx: &egui::Context, folders: bool) {
        let pick = rfd::FileDialog::new();
        let srcs = if folders { pick.set_title("Pilih folder").pick_folders() } else { pick.set_title("Pilih file").pick_files() };
        let Some(srcs) = srcs else { return };
        let Some(out) = rfd::FileDialog::new()
            .set_title("Simpan arsip sebagai")
            .set_file_name("arsip.zip")
            .add_filter("ZIP", &["zip"])
            .add_filter("7Z", &["7z"])
            .add_filter("TAR.GZ", &["tar.gz"])
            .add_filter("TAR.XZ", &["tar.xz"])
            .add_filter("TAR.BZ2", &["tar.bz2"])
            .add_filter("TAR", &["tar"])
            .save_file()
        else {
            return;
        };
        let level = self.level;
        self.spawn(ctx, move || {
            let n = core::create(&out, &srcs, level, false, &mut |_| {})?;
            let es = core::entries(&out)?;
            Ok(Msg::Loaded(out, es, format!("Arsip dibuat ({n} entri)")))
        });
    }

    fn add(&mut self, ctx: &egui::Context) {
        let Some(arc) = self.archive.clone() else { return };
        let Some(srcs) = rfd::FileDialog::new().set_title("Tambah file").pick_files() else { return };
        let level = self.level;
        self.spawn(ctx, move || {
            let n = core::create(&arc, &srcs, level, true, &mut |_| {})?;
            let es = core::entries(&arc)?;
            Ok(Msg::Loaded(arc, es, format!("{n} entri ditambahkan")))
        });
    }

    fn extract(&mut self, ctx: &egui::Context) {
        let Some(arc) = self.archive.clone() else { return };
        let Some(dest) = rfd::FileDialog::new().set_title("Ekstrak ke folder").pick_folder() else { return };
        let only = if self.selected.is_empty() {
            None
        } else {
            // memilih folder = ikut semua isinya
            let dirs: Vec<String> = self
                .selected
                .iter()
                .map(|n| format!("{}/", n.trim_end_matches('/')))
                .collect();
            Some(
                self.entries
                    .iter()
                    .filter(|e| self.selected.contains(&e.name) || dirs.iter().any(|d| e.name.starts_with(d.as_str())))
                    .map(|e| e.name.clone())
                    .collect::<HashSet<_>>(),
            )
        };
        let pw = self.password.clone();
        self.spawn(ctx, move || {
            let n = core::extract(&arc, &dest, only.as_ref(), Some(&pw), &mut |_| {})?;
            Ok(Msg::Info(format!("{n} entri diekstrak ke {}", dest.display())))
        });
    }

    fn test(&mut self, ctx: &egui::Context) {
        let Some(arc) = self.archive.clone() else { return };
        self.spawn(ctx, move || {
            core::test(&arc)?;
            Ok(Msg::Info("Arsip baik, tidak ada kesalahan.".into()))
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        while let Ok(m) = self.rx.try_recv() {
            self.busy = false;
            self.is_err = false;
            match m {
                Msg::Loaded(p, es, s) => {
                    self.selected.clear();
                    self.anchor = None;
                    self.status = format!("{s} - {}", p.display());
                    self.archive = Some(p);
                    self.entries = es;
                }
                Msg::Info(s) => self.status = s,
                Msg::Err(s) => {
                    self.status = s;
                    self.is_err = true;
                }
            }
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(p) = dropped {
            if core::detect(&p).is_ok() {
                self.open(ctx, p);
            } else {
                self.status = "File bukan arsip yang didukung.".into();
                self.is_err = true;
            }
        }

        let has = self.archive.is_some() && !self.busy;
        egui::Panel::top("bar").show(root, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!self.busy, |ui| {
                    if ui.button("📂 Buka").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Arsip", &["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz"])
                            .pick_file()
                        {
                            self.open(ctx, p);
                        }
                    }
                    if ui.button("➕ Buat dari file").clicked() {
                        self.create(ctx, false);
                    }
                    if ui.button("📁 Buat dari folder").clicked() {
                        self.create(ctx, true);
                    }
                });
                ui.separator();
                ui.add_enabled_ui(has, |ui| {
                    if ui.button("📥 Tambah").on_hover_text("Hanya untuk .zip").clicked() {
                        self.add(ctx);
                    }
                    let lbl = if self.selected.is_empty() { "📤 Ekstrak semua" } else { "📤 Ekstrak terpilih" };
                    if ui.button(lbl).clicked() {
                        self.extract(ctx);
                    }
                    if ui.button("✔ Uji").clicked() {
                        self.test(ctx);
                    }
                });
                if self.busy {
                    ui.spinner();
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(self.archive.is_some(), egui::Button::new("Pilih semua")).clicked() {
                    self.selected = self.entries.iter().map(|e| e.name.clone()).collect();
                }
                if ui.add_enabled(!self.selected.is_empty(), egui::Button::new("Batal pilih")).clicked() {
                    self.selected.clear();
                }
                ui.label("Cari:");
                ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width(160.0));
                ui.label("Password:");
                ui.add(egui::TextEdit::singleline(&mut self.password).password(true).desired_width(120.0));
                ui.label("Kompresi:");
                ui.add(egui::Slider::new(&mut self.level, 0..=9));
            });
            ui.add_space(4.0);
        });

        egui::Panel::bottom("status").show(root, |ui| {
            let color = if self.is_err { egui::Color32::LIGHT_RED } else { ui.visuals().text_color() };
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.colored_label(color, &self.status);
                if !self.selected.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format!("{} dipilih", self.selected.len()));
                    });
                }
            });
            ui.add_space(3.0);
        });

        egui::CentralPanel::default().show(root, |ui| {
            if self.archive.is_none() {
                ui.centered_and_justified(|ui| {
                    ui.heading("Seret arsip ke sini, atau klik Buka / Buat");
                });
                return;
            }
            let f = self.filter.to_lowercase();
            let vis: Vec<usize> = (0..self.entries.len())
                .filter(|&i| f.is_empty() || self.entries[i].name.to_lowercase().contains(&f))
                .collect();
            // Ctrl/Cmd+A pilih semua, Esc batal pilih
            let (all, esc) = ui.input(|i| (i.modifiers.command && i.key_pressed(egui::Key::A), i.key_pressed(egui::Key::Escape)));
            if all {
                self.selected = vis.iter().map(|&i| self.entries[i].name.clone()).collect();
            }
            if esc {
                self.selected.clear();
            }
            let mut clicked: Option<(usize, egui::Modifiers)> = None;
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("files").striped(true).num_columns(4).spacing([24.0, 4.0]).show(ui, |ui| {
                    ui.strong("Nama");
                    ui.strong("Ukuran");
                    ui.strong("Terkompresi");
                    ui.strong("Diubah");
                    ui.end_row();
                    for &i in &vis {
                        let e = &self.entries[i];
                        let sel = self.selected.contains(&e.name);
                        let icon = if e.is_dir { "📁" } else { "📄" };
                        let r = ui.selectable_label(sel, format!("{icon} {}", e.name));
                        if r.clicked() {
                            clicked = Some((i, ui.input(|inp| inp.modifiers)));
                        }
                        ui.label(if e.is_dir { String::new() } else { core::human(e.size) });
                        ui.label(e.packed.filter(|_| !e.is_dir).map(core::human).unwrap_or_default());
                        ui.label(&e.date);
                        ui.end_row();
                    }
                });
            });
            if let Some((i, m)) = clicked {
                let name = self.entries[i].name.clone();
                if m.shift && self.anchor.is_some() {
                    // rentang dari jangkar ke baris ini (di antara baris yang terlihat)
                    let pos = |idx: usize| vis.iter().position(|&v| v == idx);
                    if let (Some(a), Some(b)) = (pos(self.anchor.unwrap()), pos(i)) {
                        let (lo, hi) = (a.min(b), a.max(b));
                        if !m.command {
                            self.selected.clear();
                        }
                        for &v in &vis[lo..=hi] {
                            self.selected.insert(self.entries[v].name.clone());
                        }
                    }
                } else if m.command {
                    if !self.selected.remove(&name) {
                        self.selected.insert(name);
                    }
                    self.anchor = Some(i);
                } else {
                    self.selected.clear();
                    self.selected.insert(name);
                    self.anchor = Some(i);
                }
            }
        });
    }
}
