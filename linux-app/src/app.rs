use crate::engine::Engine;
use crate::explorer::{tree_indent, visible_name};
use crate::home::{chosen, scan_enabled, target_label, title, VolumeBrief};
use crate::layout::{footer_folder, footer_scanning, icicle_row, pack_circles, squarify, sunburst_arcs, CENTER_R};
use crate::prefs::Prefs;
use crate::rescan::{handoff_needs_reload, ignore_duplicate_rescan, DisplayKey};
use crate::trash::move_to_trash;
use crate::ui::{
    render_advisor, render_apps, render_bubble_physics, render_cleanup, render_drive_dock,
    render_duplicates, render_feedback, render_large_files, render_protection, render_smart_scan,
    render_space_map, render_speed, render_support, render_toasts, CareUiState, SidebarScreen,
};
use scanner_core::space_summary::SpaceBubble;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use scanner_core::platform::{evaluate_safety, inspector_meta, list_volumes, SafetyVerdict, VolumeRecord};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TAB_H: f32 = 32.0;
const TOOL_H: f32 = 38.0;
const FOOT_H: f32 = 28.0;
const HEADER_H: f32 = 30.0;

#[derive(Clone)]
struct VolumeUi {
    rec: VolumeRecord,
    selected: bool,
}

struct ScanTab {
    title: String,
    engine: Arc<Engine>,
    current_root: u32,
    scan_root: u32,
    selected: Option<u32>,
    generation: u64,
    engine_id: u64,
    started: Instant,
    rescanning: bool,
    last_preview: Instant,
    preview_key: DisplayKey,
}

pub struct DiamondApp {
    prefs: Prefs,
    volumes: Vec<VolumeUi>,
    focused: Option<String>,
    scan_as_admin: bool,
    tabs: Vec<ScanTab>,
    active: usize, // 0 = Home
    show_prefs: bool,
    show_search: bool,
    search_q: String,
    show_inspector: Option<u32>,
    show_preview: Option<u32>,
    show_hidden_space: bool,
    trash: Vec<(u32, String, String, u64, u16)>,
    last_mount_poll: Instant,
    confirm_perm_delete: bool,
    pending_rescan: bool,
    sidebar_collapsed: bool,
    recents: Vec<(String, String)>,
    care: CareUiState,
}

impl DiamondApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        load_fonts(&cc.egui_ctx);
        let prefs = Prefs::load();
        apply_theme(&cc.egui_ctx, &prefs.theme);
        let volumes = list_volumes()
            .into_iter()
            .map(|rec| VolumeUi {
                rec,
                selected: false,
            })
            .collect();
        Self {
            prefs,
            volumes,
            focused: None,
            scan_as_admin: false,
            tabs: Vec::new(),
            active: 0,
            show_prefs: false,
            show_search: false,
            search_q: String::new(),
            show_inspector: None,
            show_preview: None,
            show_hidden_space: false,
            trash: Vec::new(),
            last_mount_poll: Instant::now(),
            confirm_perm_delete: false,
            pending_rescan: false,
            sidebar_collapsed: false,
            recents: load_recents(),
            care: CareUiState::default(),
        }
    }

    fn refresh_volumes(&mut self) {
        let selected: Vec<String> = self
            .volumes
            .iter()
            .filter(|v| v.selected)
            .map(|v| v.rec.mount_path.clone())
            .collect();
        self.volumes = list_volumes()
            .into_iter()
            .map(|rec| VolumeUi {
                selected: selected.iter().any(|s| s == &rec.mount_path),
                rec,
            })
            .collect();
    }

    fn open_scan(&mut self, paths: Vec<String>, name: String, admin: bool) {
        let threads = if self.prefs.thread_override > 0 {
            self.prefs.thread_override
        } else {
            0
        };
        let engine = if admin {
            receive_admin_engine(&paths).or_else(|| Engine::start(&paths, &self.prefs.excluded_paths, threads))
        } else {
            Engine::start(&paths, &self.prefs.excluded_paths, threads)
        };
        if let Some(engine) = engine {
            if paths.len() == 1 {
                let target = paths[0].clone();
                self.recents.retain(|(_, p)| p != &target);
                self.recents.insert(0, (name.clone(), target));
                self.recents.truncate(6);
                save_recents(&self.recents);
            }
            let id = self.tabs.len() as u64 + 1;
            self.tabs.push(ScanTab {
                title: name,
                engine: Arc::new(engine),
                current_root: 1,
                scan_root: 1,
                selected: None,
                generation: 1,
                engine_id: id,
                started: Instant::now(),
                rescanning: false,
                last_preview: Instant::now(),
                preview_key: DisplayKey {
                    engine_id: id,
                    generation: 1,
                    root: 1,
                },
            });
            self.active = self.tabs.len();
        }
    }

    fn close_tab(&mut self, idx: usize) {
        if idx == 0 || idx > self.tabs.len() {
            return;
        }
        self.tabs.remove(idx - 1);
        if self.active >= idx {
            self.active = self.active.saturating_sub(1);
        }
        #[cfg(target_os = "linux")]
        unsafe {
            libc::malloc_trim(0);
        }
    }

    fn trigger_home_scan(&mut self) {
        let briefs: Vec<VolumeBrief> = self
            .volumes
            .iter()
            .map(|v| VolumeBrief {
                id: v.rec.mount_path.clone(),
                name: v.rec.display_name.clone(),
                used: v.rec.used_bytes,
            })
            .collect();
        let selected: Vec<String> = self
            .volumes
            .iter()
            .filter(|v| v.selected)
            .map(|v| v.rec.mount_path.clone())
            .collect();
        let picked = chosen(&briefs, &selected, self.focused.as_deref());
        if picked.is_empty() {
            return;
        }
        let paths: Vec<String> = picked.iter().map(|v| v.id.clone()).collect();
        let name = target_label(&picked.into_iter().cloned().collect::<Vec<_>>());
        self.open_scan(paths, name, self.scan_as_admin);
    }
}

impl eframe::App for DiamondApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.last_mount_poll.elapsed() > Duration::from_secs(2) {
            self.refresh_volumes();
            self.last_mount_poll = Instant::now();
        }
        handle_shortcuts(self, ctx);
        if ctx.input(|i| !i.raw.dropped_files.is_empty()) {
            let paths: Vec<String> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.as_ref().map(|p| p.to_string_lossy().into_owned()))
                    .collect()
            });
            if !paths.is_empty() {
                let name = PathBuf::from(&paths[0])
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Folder".into());
                self.open_scan(paths, name, false);
            }
        }

        let prefs_snap = self.prefs.clone();
        let fmt = move |b: u64| prefs_snap.format_bytes(b);
        self.care.poll_workers(&fmt);

        let side_w = if self.sidebar_collapsed { 56.0 } else { 208.0 };
        egui::SidePanel::left("sidebar")
            .exact_width(side_w)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if !self.sidebar_collapsed {
                        ui.label(RichText::new("DiamondDisk").strong().size(13.5));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let icon = if self.sidebar_collapsed { "»" } else { "«" };
                        if ui.small_button(icon).on_hover_text("Toggle Sidebar").clicked() {
                            self.sidebar_collapsed = !self.sidebar_collapsed;
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if !self.sidebar_collapsed {
                        ui.label(RichText::new("ANALYZE").size(10.0).strong().weak());
                    }
                    for s in [SidebarScreen::Volumes, SidebarScreen::SpaceMap] {
                        let lbl = if self.sidebar_collapsed { &s.label()[..1] } else { s.label() };
                        if ui.selectable_label(self.care.screen == s, lbl).on_hover_text(s.label()).clicked() {
                            self.care.screen = s;
                        }
                    }
                    ui.add_space(8.0);
                    if !self.sidebar_collapsed {
                        ui.label(RichText::new("CLEAN & OPTIMIZE").size(10.0).strong().weak());
                    }
                    for s in [
                        SidebarScreen::SmartScan,
                        SidebarScreen::Cleanup,
                        SidebarScreen::LargeFiles,
                        SidebarScreen::Duplicates,
                        SidebarScreen::Advisor,
                    ] {
                        let lbl = if self.sidebar_collapsed { &s.label()[..1] } else { s.label() };
                        if ui.selectable_label(self.care.screen == s, lbl).on_hover_text(s.label()).clicked() {
                            self.care.screen = s;
                        }
                    }
                    ui.add_space(8.0);
                    if !self.sidebar_collapsed {
                        ui.label(RichText::new("SYSTEM").size(10.0).strong().weak());
                    }
                    for s in [SidebarScreen::Speed, SidebarScreen::Apps, SidebarScreen::Protection] {
                        let lbl = if self.sidebar_collapsed { &s.label()[..1] } else { s.label() };
                        if ui.selectable_label(self.care.screen == s, lbl).on_hover_text(s.label()).clicked() {
                            self.care.screen = s;
                        }
                    }
                });
                if !self.sidebar_collapsed {
                    ui.separator();
                    let recs: Vec<VolumeRecord> = self.volumes.iter().map(|v| v.rec.clone()).collect();
                    let reclaim = self.care.safe_reclaimable_bytes();
                    if let Some(mnt) = render_drive_dock(ui, &recs, reclaim, &fmt) {
                        self.care.screen = SidebarScreen::Volumes;
                        self.focused = Some(mnt);
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if !self.sidebar_collapsed {
                        if ui.selectable_label(self.care.screen == SidebarScreen::Feedback, "Feedback").clicked() {
                            self.care.screen = SidebarScreen::Feedback;
                        }
                        if ui.selectable_label(self.care.screen == SidebarScreen::Support, "Support").clicked() {
                            self.care.screen = SidebarScreen::Support;
                        }
                    }
                    if ui.small_button("Prefs").clicked() {
                        self.show_prefs = true;
                    }
                });
            });

        egui::TopBottomPanel::top("tabs")
            .exact_height(TAB_H)
            .show(ctx, |ui| tab_bar(self, ui));
        egui::TopBottomPanel::top("viewmenu")
            .exact_height(24.0)
            .show(ctx, |ui| view_menu(self, ui));

        let vol_recs: Vec<VolumeRecord> = self.volumes.iter().map(|v| v.rec.clone()).collect();
        let active_tree = if self.active > 0 {
            self.tabs.get(self.active - 1).map(|t| t.engine.tree_arc())
        } else {
            None
        };

        match self.care.screen {
            SidebarScreen::Volumes => {
                if self.active == 0 {
                    egui::CentralPanel::default().show(ctx, |ui| show_home(self, ui));
                } else {
                    analysis(self, ctx);
                }
            }
            SidebarScreen::SpaceMap => {
                egui::CentralPanel::default().show(ctx, |ui| render_space_map(&mut self.care, ui, ctx, &vol_recs, &fmt));
            }
            SidebarScreen::SmartScan => {
                egui::CentralPanel::default().show(ctx, |ui| render_smart_scan(&mut self.care, ui, ctx, &fmt));
            }
            SidebarScreen::Cleanup => {
                egui::CentralPanel::default().show(ctx, |ui| render_cleanup(&mut self.care, ui, ctx, &fmt));
            }
            SidebarScreen::LargeFiles => {
                egui::CentralPanel::default().show(ctx, |ui| render_large_files(&mut self.care, ui, ctx, active_tree, &fmt));
            }
            SidebarScreen::Duplicates => {
                egui::CentralPanel::default().show(ctx, |ui| render_duplicates(&mut self.care, ui, ctx, &fmt));
            }
            SidebarScreen::Advisor => {
                egui::CentralPanel::default().show(ctx, |ui| render_advisor(&mut self.care, ui));
            }
            SidebarScreen::Speed => {
                egui::CentralPanel::default().show(ctx, |ui| render_speed(&mut self.care, ui));
            }
            SidebarScreen::Apps => {
                egui::CentralPanel::default().show(ctx, |ui| render_apps(&mut self.care, ui, ctx, &fmt));
            }
            SidebarScreen::Protection => {
                egui::CentralPanel::default().show(ctx, |ui| render_protection(&mut self.care, ui));
            }
            SidebarScreen::Feedback => {
                egui::CentralPanel::default().show(ctx, |ui| render_feedback(&mut self.care, ui));
            }
            SidebarScreen::Support => {
                egui::CentralPanel::default().show(ctx, render_support);
            }
        }
        render_toasts(&self.care, ctx);

        if self.show_prefs {
            prefs_window(self, ctx);
        }
        if self.show_search {
            search_window(self, ctx);
        }
        inspector_window(self, ctx);
        preview_window(self, ctx);
        hidden_space_window(self, ctx);

        if self.pending_rescan {
            self.pending_rescan = false;
            start_rescan(self);
        }
        if self.active > 0 {
            poll_rescan_complete(self);
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
}

fn handle_shortcuts(app: &mut DiamondApp, ctx: &egui::Context) {
    ctx.input(|i| {
        if i.key_pressed(egui::Key::T) && i.modifiers.command {
            app.active = 0;
        }
        if i.key_pressed(egui::Key::W) && i.modifiers.command && app.active > 0 {
            app.close_tab(app.active);
        }
        for n in 1..=9 {
            let key = match n {
                1 => egui::Key::Num1,
                2 => egui::Key::Num2,
                3 => egui::Key::Num3,
                4 => egui::Key::Num4,
                5 => egui::Key::Num5,
                6 => egui::Key::Num6,
                7 => egui::Key::Num7,
                8 => egui::Key::Num8,
                _ => egui::Key::Num9,
            };
            if i.key_pressed(key) && i.modifiers.command {
                if n == 1 {
                    app.active = 0;
                } else if (n as usize) <= app.tabs.len() + 1 {
                    app.active = n as usize - 1;
                }
            }
        }
        if i.key_pressed(egui::Key::Comma) && i.modifiers.command {
            app.show_prefs = true;
        }
        if i.key_pressed(egui::Key::F) && i.modifiers.command && app.active > 0 {
            app.show_search = true;
        }
        if i.key_pressed(egui::Key::R) && i.modifiers.command && app.active > 0 {
            start_rescan(app);
        }
        if i.key_pressed(egui::Key::I) && i.modifiers.command && app.active > 0 {
            if let Some(tab) = app.tabs.get(app.active - 1) {
                app.show_inspector = tab.selected;
            }
        }
        if i.key_pressed(egui::Key::Space) && app.active > 0 {
            if let Some(tab) = app.tabs.get(app.active - 1) {
                app.show_preview = tab.selected;
            }
        }
        if i.key_pressed(egui::Key::Enter) && app.active == 0 {
            // handled after input borrow
        }
        if i.key_pressed(egui::Key::Escape) && app.active > 0 {
            if let Some(tab) = app.tabs.get(app.active - 1) {
                tab.engine.cancel();
            }
        }
    });
    if app.active == 0 && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
        app.trigger_home_scan();
    }
}

fn tab_bar(app: &mut DiamondApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if ui.selectable_label(app.active == 0, "Home").clicked() {
            app.active = 0;
        }
        let mut close = None;
        for (i, tab) in app.tabs.iter().enumerate() {
            let idx = i + 1;
            ui.horizontal(|ui| {
                if ui.selectable_label(app.active == idx, &tab.title).clicked() {
                    app.active = idx;
                }
                if ui.small_button("×").clicked() {
                    close = Some(idx);
                }
            });
        }
        if ui.button("+").on_hover_text("New Scan (Home)").clicked() {
            app.active = 0;
        }
        if let Some(idx) = close {
            app.close_tab(idx);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("⚙").on_hover_text("Preferences").clicked() {
                app.show_prefs = true;
            }
        });
    });
}

fn view_menu(app: &mut DiamondApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.menu_button("View", |ui| {
            for v in ["Sunburst", "Treemap", "Circle Packing", "Icicle", "Bubble Physics"] {
                if ui.radio_value(&mut app.prefs.visualization, v.to_string(), v).clicked() {
                    app.prefs.save();
                }
            }
            ui.separator();
            for v in ["Split", "Left", "Right"] {
                if ui.radio_value(&mut app.prefs.pane_layout, v.to_string(), v).clicked() {
                    app.prefs.save();
                }
            }
            ui.separator();
            for v in ["Tree", "List", "Icon"] {
                if ui.radio_value(&mut app.prefs.browser, v.to_string(), v).clicked() {
                    app.prefs.save();
                }
            }
            ui.separator();
            if ui
                .checkbox(&mut app.prefs.show_hidden, "Show Hidden Files")
                .clicked()
            {
                app.prefs.save();
            }
            for v in ["Middle", "Tail", "Scroll Name"] {
                if ui.radio_value(&mut app.prefs.truncation, v.to_string(), v).clicked() {
                    app.prefs.save();
                }
            }
        });
    });
}

fn show_home(app: &mut DiamondApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Volumes & Folders");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label("Local volumes");
        });
    });
    ui.separator();
    ui.horizontal(|ui| {
        let right_w = 340.0_f32.clamp(290.0, 380.0);
        let left_w = (ui.available_width() - right_w - 8.0).max(200.0);
        ui.allocate_ui(Vec2::new(left_w, ui.available_height()), |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                volume_group(app, ui, "INTERNAL DISKS", |v| v.rec.media_class <= 1);
                volume_group(app, ui, "EXTERNAL & REMOVABLE", |v| v.rec.media_class == 2 || v.rec.media_class == 4);
                volume_group(app, ui, "NETWORK VOLUMES", |v| v.rec.media_class == 3);
                if !app.recents.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new("RECENT SCANS").size(10.0).strong().weak());
                    let recents_copy = app.recents.clone();
                    for (rname, rpath) in recents_copy {
                        if ui.button(format!("{rname} — {rpath}")).clicked() {
                            app.open_scan(vec![rpath], rname, false);
                        }
                    }
                }
                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.label("Drop folders or libraries here to scan");
                    if ui.button("Choose Folder(s)...").clicked() {
                        if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                            let strs: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                            if !strs.is_empty() {
                                let name = PathBuf::from(&strs[0])
                                    .file_name()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "Folder".into());
                                app.open_scan(strs, name, false);
                            }
                        }
                    }
                });
            });
        });
        ui.separator();
        ui.allocate_ui(Vec2::new(right_w, ui.available_height()), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                let selected: Vec<String> = app
                    .volumes
                    .iter()
                    .filter(|v| v.selected)
                    .map(|v| v.rec.mount_path.clone())
                    .collect();
                let enabled = scan_enabled(&selected, app.focused.as_deref());
                ui.label(RichText::new(title(enabled)).small().weak());
                let briefs: Vec<VolumeBrief> = app
                    .volumes
                    .iter()
                    .map(|v| VolumeBrief {
                        id: v.rec.mount_path.clone(),
                        name: v.rec.display_name.clone(),
                        used: v.rec.used_bytes,
                    })
                    .collect();
                let picked: Vec<VolumeBrief> = chosen(&briefs, &selected, app.focused.as_deref())
                    .into_iter()
                    .cloned()
                    .collect();
                if !picked.is_empty() {
                    ui.label(RichText::new(target_label(&picked)).heading());
                    let used: u64 = picked.iter().map(|v| v.used).sum();
                    ui.label(format!("{} used", app.prefs.format_bytes(used)));
                }
                ui.add_space(12.0);
                if circular_scan_button(ui, enabled, app.scan_as_admin) {
                    app.trigger_home_scan();
                }
                ui.add_space(18.0);
                ui.add_enabled(enabled, egui::Checkbox::new(&mut app.scan_as_admin, "Scan as Administrator"));
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.label(RichText::new("100% Local · Metadata Only").small().weak());
                });
            });
        });
    });
}

fn volume_group(app: &mut DiamondApp, ui: &mut egui::Ui, title: &str, pred: impl Fn(&VolumeUi) -> bool) {
    let ids: Vec<usize> = app
        .volumes
        .iter()
        .enumerate()
        .filter(|(_, v)| pred(v))
        .map(|(i, _)| i)
        .collect();
    if ids.is_empty() {
        return;
    }
    ui.label(RichText::new(title).small().strong());
    for i in ids {
        let path = app.volumes[i].rec.mount_path.clone();
        let name = app.volumes[i].rec.display_name.clone();
        let fs = app.volumes[i].rec.filesystem.clone();
        let used = app.volumes[i].rec.used_bytes;
        let total = app.volumes[i].rec.total_bytes.max(1);
        let selected = app.focused.as_deref() == Some(path.as_str());
        let resp = ui.selectable_label(selected, format!("{name}  {fs}"));
        if resp.clicked() {
            app.focused = Some(path.clone());
            for (j, v) in app.volumes.iter_mut().enumerate() {
                v.selected = j == i;
            }
        }
        if resp.double_clicked() {
            app.open_scan(vec![path.clone()], name.clone(), false);
        }
        let frac = used as f32 / total as f32;
        ui.add(egui::ProgressBar::new(frac).desired_width(ui.available_width()));
        ui.label(
            RichText::new(format!(
                "Used {} · Free {} · {} total",
                app.prefs.format_bytes(used),
                app.prefs.format_bytes(app.volumes[i].rec.free_bytes),
                app.prefs.format_bytes(app.volumes[i].rec.total_bytes)
            ))
            .small()
            .weak(),
        );
        ui.add_space(6.0);
    }
}

fn circular_scan_button(ui: &mut egui::Ui, enabled: bool, admin: bool) -> bool {
    let size = Vec2::splat(140.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let center = rect.center();
    let fill = if !enabled {
        Color32::from_gray(90)
    } else {
        Color32::from_rgb(14, 165, 233)
    };
    painter.circle_filled(center, 70.0, fill);
    let ring = if admin {
        Color32::from_rgb(245, 158, 11)
    } else {
        Color32::from_rgb(34, 211, 238)
    };
    painter.circle_stroke(center, 68.0, Stroke::new(4.0_f32, ring));
    painter.text(
        center + Vec2::new(0.0, -8.0),
        egui::Align2::CENTER_CENTER,
        "◆",
        egui::FontId::proportional(22.0),
        Color32::WHITE,
    );
    painter.text(
        center + Vec2::new(0.0, 16.0),
        egui::Align2::CENTER_CENTER,
        "Scan",
        egui::FontId::proportional(18.0),
        Color32::WHITE,
    );
    enabled && resp.clicked()
}

fn analysis(app: &mut DiamondApp, ctx: &egui::Context) {
    egui::TopBottomPanel::top("toolbar")
        .exact_height(TOOL_H)
        .show(ctx, |ui| toolbar(app, ui));
    egui::TopBottomPanel::bottom("trash")
        .show(ctx, |ui| trash_drawer(app, ui));
    egui::CentralPanel::default().show(ctx, |ui| {
        let layout = app.prefs.pane_layout.clone();
        match layout.as_str() {
            "Left" => viz_pane(app, ui),
            "Right" => explorer_pane(app, ui),
            _ => {
                ui.columns(2, |cols| {
                    viz_pane(app, &mut cols[0]);
                    explorer_pane(app, &mut cols[1]);
                });
            }
        }
    });
}

fn toolbar(app: &mut DiamondApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if ui.button("<").on_hover_text("Back / Up").clicked() {
            go_up(app);
        }
        ui.separator();
        ui.selectable_value(&mut app.prefs.visualization, "Sunburst".into(), "Sunburst");
        ui.selectable_value(&mut app.prefs.visualization, "Treemap".into(), "Treemap");
        ui.selectable_value(&mut app.prefs.visualization, "Circle Packing".into(), "Pack");
        ui.selectable_value(&mut app.prefs.visualization, "Icicle".into(), "Icicle");
        ui.selectable_value(&mut app.prefs.visualization, "Bubble Physics".into(), "Bubbles");
        ui.separator();
        ui.selectable_value(&mut app.prefs.pane_layout, "Split".into(), "Split");
        ui.selectable_value(&mut app.prefs.pane_layout, "Left".into(), "Left");
        ui.selectable_value(&mut app.prefs.pane_layout, "Right".into(), "Right");
        ui.separator();
        ui.selectable_value(&mut app.prefs.browser, "Tree".into(), "Tree");
        ui.selectable_value(&mut app.prefs.browser, "List".into(), "List");
        ui.selectable_value(&mut app.prefs.browser, "Icon".into(), "Icon");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button("Export", |ui| {
                if ui.button("CSV").clicked() {
                    export_scan(app, false);
                }
                if ui.button("JSON").clicked() {
                    export_scan(app, true);
                }
            });
            let busy = app
                .tabs
                .get(app.active.saturating_sub(1))
                .map(|t| t.rescanning)
                .unwrap_or(false);
            if ui.add_enabled(!busy, egui::Button::new(if busy { "…" } else { "Rescan" })).clicked() {
                start_rescan(app);
            }
            if ui.button("Search").clicked() {
                app.show_search = true;
            }
            if hidden_toggle(ui, app.prefs.show_hidden).clicked() {
                app.prefs.show_hidden = !app.prefs.show_hidden;
            }
            if let Some(tab) = app.tabs.get(app.active - 1) {
                let denied = tab.engine.denied();
                if !denied.is_empty() {
                    ui.colored_label(Color32::from_rgb(245, 158, 11), format!("⚠ {}", denied.len()));
                }
            }
        });
    });
}

fn viz_pane(app: &mut DiamondApp, ui: &mut egui::Ui) {
    let Some(tab) = app.tabs.get_mut(app.active - 1) else { return };
    let prog = tab.engine.progress();
    let scanning = prog.state == 0 || prog.state == 1;
    if scanning && tab.last_preview.elapsed() >= Duration::from_millis(300) {
        let _ = tab.engine.live_preview();
        tab.last_preview = Instant::now();
    } else if tab.generation == 1 && prog.state == 2 {
        tab.generation = 2;
        tab.scan_root = 1;
        tab.current_root = 1;
    }
    let key = DisplayKey {
        engine_id: tab.engine_id,
        generation: tab.generation,
        root: tab.current_root,
    };
    if handoff_needs_reload(tab.preview_key, key) {
        tab.preview_key = key;
    }
    let root = tab.current_root;
    let hidden = app.prefs.show_hidden;
    let kids = tab.engine.children(root, 0, 256, hidden);
    let summary = tab.engine.summary(root);
    let total = summary.map(|s| s.allocated_bytes).unwrap_or(0);
    let avail = ui.available_size() - Vec2::new(0.0, FOOT_H);
    let (rect, resp) = ui.allocate_exact_size(avail, Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    match app.prefs.visualization.as_str() {
        "Treemap" => {
            let sizes: Vec<f64> = kids.iter().map(|k| k.size as f64).collect();
            let tiles = squarify(&sizes, rect.min.x, rect.min.y, rect.width(), rect.height());
            for (k, t) in kids.iter().zip(tiles) {
                let r = Rect::from_min_size(Pos2::new(t.x, t.y), Vec2::new(t.w.max(0.0), t.h.max(0.0)));
                painter.rect_filled(r, 1.0, color_for(k.id));
                if t.w > 40.0 && t.h > 14.0 {
                    painter.text(r.min + Vec2::splat(3.0), egui::Align2::LEFT_TOP, &k.name, egui::FontId::proportional(11.0), Color32::WHITE);
                }
            }
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    for (k, t) in kids.iter().zip(squarify(&sizes, rect.min.x, rect.min.y, rect.width(), rect.height())) {
                        let r = Rect::from_min_size(Pos2::new(t.x, t.y), Vec2::new(t.w, t.h));
                        if r.contains(pos) {
                            if k.is_virtual() && k.name == "Hidden Space" {
                                app.show_hidden_space = true;
                            } else if k.is_dir() {
                                tab.current_root = k.id;
                                tab.generation += 1;
                            }
                            tab.selected = Some(k.id);
                            break;
                        }
                    }
                }
            }
        }
        "Icicle" => {
            let row = icicle_row(
                &kids.iter().map(|k| (k.id, k.name.clone(), k.size)).collect::<Vec<_>>(),
                total,
                rect.width() as f64,
            );
            let h = rect.height() / 6.0;
            painter.rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width(), h)), 0.0, color_for(root));
            let click_pos = if resp.clicked() { resp.interact_pointer_pos() } else { None };
            for (x0, x1, id, name, _) in row {
                let r = Rect::from_min_max(
                    Pos2::new(rect.min.x + x0 as f32, rect.min.y + h),
                    Pos2::new(rect.min.x + x1 as f32, rect.min.y + h * 2.0),
                );
                painter.rect_filled(r, 0.0, color_for(id));
                if r.width() > 36.0 {
                    painter.text(r.min + Vec2::splat(2.0), egui::Align2::LEFT_TOP, name, egui::FontId::proportional(10.0), Color32::WHITE);
                }
                if let Some(pos) = click_pos {
                    if r.contains(pos) {
                        if let Some(k) = kids.iter().find(|c| c.id == id) {
                            if k.is_dir() {
                                tab.current_root = k.id;
                                tab.generation += 1;
                            }
                            tab.selected = Some(k.id);
                        }
                    }
                }
            }
        }
        "Bubble Physics" => {
            let bubbles: Vec<SpaceBubble> = kids
                .iter()
                .take(12)
                .map(|k| SpaceBubble {
                    name: k.name.clone(),
                    path: k.id.to_string(),
                    size: k.size,
                    kind: if k.is_dir() { "folder" } else { "file" },
                    icon: if k.is_dir() { "folder" } else { "file" },
                    reclaimable: 0,
                })
                .collect();
            let fmt = |b: u64| app.prefs.format_bytes(b);
            let mut drill: Option<u32> = None;
            render_bubble_physics(ui, &bubbles, &fmt, |b| {
                if b.kind == "folder" {
                    if let Ok(id) = b.path.parse::<u32>() {
                        drill = Some(id);
                    }
                }
            });
            if let Some(id) = drill {
                tab.current_root = id;
                tab.generation += 1;
            }
        }
        "Circle Packing" => {
            let circles = pack_circles(&kids.iter().map(|k| k.size as f64).collect::<Vec<_>>());
            let scale = rect.width().min(rect.height()) / 8.0;
            let click_pos = if resp.clicked() { resp.interact_pointer_pos() } else { None };
            for (k, c) in kids.iter().zip(circles) {
                let center = rect.center() + Vec2::new(c.0 as f32 * scale / 20.0, c.1 as f32 * scale / 20.0);
                let rad = (c.2 as f32 * scale / 20.0).max(2.0);
                painter.circle_filled(center, rad, color_for(k.id));
                if let Some(pos) = click_pos {
                    if pos.distance(center) <= rad {
                        if k.is_dir() {
                            tab.current_root = k.id;
                            tab.generation += 1;
                        }
                        tab.selected = Some(k.id);
                    }
                }
            }
        }
        _ => {
            let arcs = sunburst_arcs(
                &kids.iter().map(|k| (k.id, k.name.clone(), k.size, k.is_dir())).collect::<Vec<_>>(),
                total,
            );
            let radius = rect.width().min(rect.height()) * 0.48;
            let center = rect.center();
            painter.circle_filled(center, radius * CENTER_R as f32, Color32::from_rgb(15, 23, 42));
            painter.line_segment(
                [
                    center + Vec2::new(-radius * CENTER_R as f32, -radius * CENTER_R as f32 / 3.0),
                    center + Vec2::new(radius * CENTER_R as f32, -radius * CENTER_R as f32 / 3.0),
                ],
                Stroke::new(1.0_f32, Color32::GRAY),
            );
            painter.text(center + Vec2::new(0.0, -radius * 0.12), egui::Align2::CENTER_CENTER, "↑ Up", egui::FontId::proportional(12.0), Color32::WHITE);
            painter.text(
                center + Vec2::new(0.0, radius * 0.08),
                egui::Align2::CENTER_CENTER,
                format!("{}\n{}", tab.engine.name(root), app.prefs.format_bytes(total)),
                egui::FontId::proportional(11.0),
                Color32::WHITE,
            );
            for arc in &arcs {
                let _ = (&arc.name, arc.size);
                draw_arc(&painter, center, radius, arc, color_for(arc.node_id));
            }
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let d = pos - center;
                    let r = d.length() / radius;
                    if r <= CENTER_R as f32 {
                        if d.y < -(radius * CENTER_R as f32) / 3.0 && tab.current_root != tab.scan_root {
                            if let Some(s) = tab.engine.summary(tab.current_root) {
                                tab.current_root = s.parent_id.max(1);
                                tab.generation += 1;
                            }
                        }
                    } else {
                        let mut ang = d.y.atan2(d.x) as f64;
                        if ang < 0.0 {
                            ang += std::f64::consts::TAU;
                        }
                        if let Some(hit) = arcs.iter().find(|a| ang >= a.start && ang <= a.end) {
                            if hit.aggregate {
                                // scroll-to-tail handled by explorer remaining rows
                            } else if hit.is_dir {
                                tab.current_root = hit.node_id;
                                tab.generation += 1;
                            }
                            tab.selected = Some(hit.node_id);
                        }
                    }
                }
            }
        }
    }
    if scanning {
        ui.put(
            rect.shrink(40.0),
            egui::Label::new(format!(
                "Scanning… {} files · {} · {:.0}s\nCancel Scan (Esc)",
                prog.files_scanned,
                app.prefs.format_bytes(prog.bytes_scanned),
                tab.started.elapsed().as_secs_f32()
            )),
        );
    }
    ui.allocate_ui(Vec2::new(ui.available_width(), FOOT_H), |ui| {
        ui.horizontal(|ui| {
            if ui.button("↑ Up").clicked() {
                go_up(app);
            }
            if let Some(tab) = app.tabs.get(app.active - 1) {
                let prog = tab.engine.progress();
                if prog.state == 0 || prog.state == 1 {
                    ui.label(footer_scanning(prog.files_scanned, prog.bytes_scanned, |b| app.prefs.format_bytes(b)));
                } else {
                    let cur = tab.engine.summary(tab.current_root);
                    let tot = tab.engine.summary(tab.scan_root);
                    if let Some(c) = cur {
                        ui.label(format!("Current {}", footer_folder(c.item_count, c.allocated_bytes, |b| app.prefs.format_bytes(b))));
                    }
                    if let Some(sel) = tab.selected {
                        ui.label(format!("{} · {}", tab.engine.name(sel), app.prefs.format_bytes(tab.engine.summary(sel).map(|s| s.allocated_bytes).unwrap_or(0))));
                    } else {
                        ui.label("—");
                    }
                    if let Some(t) = tot {
                        ui.label(format!("Total {}", footer_folder(t.item_count, t.allocated_bytes, |b| app.prefs.format_bytes(b))));
                    }
                }
            }
        });
    });
}

fn explorer_pane(app: &mut DiamondApp, ui: &mut egui::Ui) {
    ui.allocate_ui(Vec2::new(ui.available_width(), HEADER_H), |ui| {
        ui.horizontal(|ui| {
            if ui.button("↑ Up").clicked() {
                go_up(app);
            }
            breadcrumb(app, ui);
        });
    });
    let hidden = app.prefs.show_hidden;
    let trunc = app.prefs.truncation.clone();
    let binary = app.prefs.size_binary;
    let Some(tab) = app.tabs.get_mut(app.active - 1) else { return };
    let count = tab.engine.child_count(tab.current_root, hidden);
    let rows = tab.engine.children(tab.current_root, 0, count.min(5000) as u32, hidden);
    let mode = app.prefs.browser.clone();
    egui::ScrollArea::vertical().show_rows(ui, 20.0, rows.len(), |ui, range| {
        for i in range {
            let item = &rows[i];
            let depth = if mode == "Tree" { 1 } else { 0 };
            ui.horizontal(|ui| {
                ui.add_space((tree_indent(depth, 10) * 12) as f32);
                let label = visible_name(&item.name, &trunc, 48);
                let resp = ui.selectable_label(tab.selected == Some(item.id), label);
                if resp.clicked() {
                    tab.selected = Some(item.id);
                }
                if resp.double_clicked() && item.is_dir() {
                    tab.current_root = item.id;
                    tab.generation += 1;
                }
                resp.on_hover_text(&item.name);
                if item.is_hidden() {
                    hidden_mark(ui);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(app.prefs.format_bytes(item.size));
                    let _ = crate::layout::size_column_label(binary);
                });
            });
            ui.interact(ui.max_rect(), ui.id().with(item.id), Sense::click()).context_menu(|ui| {
                if ui.button("Reveal in File Manager").clicked() {
                    let p = tab.engine.full_path(item.id);
                    let _ = open::that(PathBuf::from(p).parent().unwrap_or(PathBuf::from("/").as_path()));
                    ui.close_menu();
                }
                if ui.button("Open").clicked() {
                    let _ = open::that(tab.engine.full_path(item.id));
                    ui.close_menu();
                }
                if ui.button("Copy Path").clicked() {
                    ui.ctx().copy_text(tab.engine.full_path(item.id));
                    ui.close_menu();
                }
                if ui.button("Mark for Trash").clicked() {
                    app.trash.push((item.id, item.name.clone(), tab.engine.full_path(item.id), item.size, item.flags));
                    ui.close_menu();
                }
                if ui.button("Get Info").clicked() {
                    app.show_inspector = Some(item.id);
                    ui.close_menu();
                }
                if ui.button("Rescan Folder").clicked() {
                    tab.selected = Some(item.id);
                    app.pending_rescan = true;
                    ui.close_menu();
                }
            });
        }
    });
}

fn trash_drawer(app: &mut DiamondApp, ui: &mut egui::Ui) {
    if let Some(tab) = app.tabs.get(app.active.saturating_sub(1)) {
        if tab.rescanning {
            let (f, b, _) = tab.engine.rescan_progress();
            ui.label(format!(
                "Rescanning {}… {} files · {}",
                tab.engine.name(tab.current_root),
                f,
                app.prefs.format_bytes(b)
            ));
        }
    }
    ui.horizontal(|ui| {
        ui.label(format!("Trash Queue · {} marked", app.trash.len()));
        if ui.button("Move to Trash").clicked() {
            let items = app.trash.clone();
            for (id, _, path, _, flags) in items {
                match evaluate_safety(&path, flags, false, false) {
                    SafetyVerdict::HardBlocked => {}
                    _ => {
                        if move_to_trash(PathBuf::from(&path).as_path()).is_ok() {
                            if let Some(tab) = app.tabs.get(app.active - 1) {
                                tab.engine.mark_deleted(id);
                            }
                            app.trash.retain(|t| t.0 != id);
                        }
                    }
                }
            }
        }
        if ui.button("Delete Permanently…").clicked() {
            app.confirm_perm_delete = true;
        }
    });
    if app.confirm_perm_delete {
        ui.horizontal(|ui| {
            ui.label("Permanently delete marked items?");
            if ui.button("Delete").clicked() {
                for (id, _, path, _, flags) in app.trash.clone() {
                    if evaluate_safety(&path, flags, false, false) != SafetyVerdict::HardBlocked {
                        let _ = std::fs::remove_dir_all(&path).or_else(|_| std::fs::remove_file(&path));
                        if let Some(tab) = app.tabs.get(app.active - 1) {
                            tab.engine.mark_deleted(id);
                        }
                    }
                }
                app.trash.clear();
                app.confirm_perm_delete = false;
            }
            if ui.button("Cancel").clicked() {
                app.confirm_perm_delete = false;
            }
        });
    }
}

fn hidden_toggle(ui: &mut egui::Ui, showing: bool) -> egui::Response {
    let resp = ui.add(egui::Button::new("").min_size(Vec2::splat(22.0)));
    paint_hidden_eye(ui, resp.rect, if showing { ui.visuals().text_color() } else { ui.visuals().weak_text_color() });
    resp.on_hover_text(if showing { "Hide hidden files" } else { "Show hidden files" })
}

fn hidden_mark(ui: &mut egui::Ui) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), Sense::hover());
    let mark = Rect::from_center_size(rect.center() - Vec2::new(0.0, 3.0), Vec2::splat(11.0));
    paint_hidden_eye(ui, mark, ui.visuals().weak_text_color());
    resp.on_hover_text("Hidden");
}

fn paint_hidden_eye(ui: &egui::Ui, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.2_f32, color);
    ui.painter().circle_stroke(c, rect.width() * 0.28, stroke);
    ui.painter().circle_filled(c, rect.width() * 0.10, color);
    ui.painter().line_segment(
        [rect.left_top() + Vec2::new(2.0, 2.0), rect.right_bottom() - Vec2::new(2.0, 2.0)],
        stroke,
    );
}

fn prefs_window(app: &mut DiamondApp, ctx: &egui::Context) {
    egui::Window::new("Preferences").open(&mut app.show_prefs).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.radio_value(&mut app.prefs.theme, "System".into(), "System");
            ui.radio_value(&mut app.prefs.theme, "Light".into(), "Light");
            ui.radio_value(&mut app.prefs.theme, "Dark".into(), "Dark");
        });
        ui.checkbox(&mut app.prefs.size_binary, "Binary sizes (GiB)");
        ui.checkbox(&mut app.prefs.show_hidden, "Show Hidden Files");
        ui.checkbox(&mut app.prefs.default_trash, "Default to Move to Trash");
        ui.add(egui::Slider::new(&mut app.prefs.thread_override, 0..=16).text("Thread override (0=auto)"));
        if ui.button("Save").clicked() {
            apply_theme(ctx, &app.prefs.theme);
            app.prefs.save();
        }
    });
}

fn search_window(app: &mut DiamondApp, ctx: &egui::Context) {
    let mut open = app.show_search;
    let mut picked = None;
    egui::Window::new("Search").open(&mut open).show(ctx, |ui| {
        ui.text_edit_singleline(&mut app.search_q);
        if let Some(tab) = app.tabs.get_mut(app.active.saturating_sub(1)) {
            for id in tab.engine.search(&app.search_q, 0, 0, app.prefs.show_hidden, 50) {
                if ui.button(tab.engine.full_path(id)).clicked() {
                    picked = Some(id);
                }
            }
            if let Some(id) = picked {
                tab.selected = Some(id);
            }
        }
    });
    app.show_search = open && picked.is_none();
}

fn inspector_window(app: &mut DiamondApp, ctx: &egui::Context) {
    let Some(id) = app.show_inspector else { return };
    let mut open = true;
    egui::Window::new("File Inspector").open(&mut open).show(ctx, |ui| {
        if let Some(tab) = app.tabs.get(app.active.saturating_sub(1)) {
            let path = tab.engine.full_path(id);
            ui.label(&path);
            if let Some(meta) = inspector_meta(path.as_bytes()) {
                ui.label(format!("Allocated {}", app.prefs.format_bytes(meta.allocated_bytes)));
                ui.label(format!("Logical {}", app.prefs.format_bytes(meta.logical_bytes)));
                ui.label(format!("Inode {} · links {}", meta.inode, meta.link_count));
            }
        }
    });
    if !open {
        app.show_inspector = None;
    }
}

fn preview_window(app: &mut DiamondApp, ctx: &egui::Context) {
    let Some(id) = app.show_preview else { return };
    let mut open = true;
    egui::Window::new("Preview").open(&mut open).show(ctx, |ui| {
        if let Some(tab) = app.tabs.get(app.active.saturating_sub(1)) {
            let path = tab.engine.full_path(id);
            ui.label(&path);
            if let Ok(text) = std::fs::read_to_string(&path) {
                ui.label(text.chars().take(4000).collect::<String>());
            }
            if ui.button("Open with default app").clicked() {
                let _ = open::that(&path);
            }
        }
    });
    if !open {
        app.show_preview = None;
    }
}

fn hidden_space_window(app: &mut DiamondApp, ctx: &egui::Context) {
    if !app.show_hidden_space {
        return;
    }
    egui::Window::new("Hidden Space").open(&mut app.show_hidden_space).show(ctx, |ui| {
        ui.label("Hidden Space is volume used bytes minus scanned allocated bytes (purgeable, snapshots, metadata).");
    });
}

fn start_rescan(app: &mut DiamondApp) {
    let Some(tab) = app.tabs.get_mut(app.active.saturating_sub(1)) else { return };
    if ignore_duplicate_rescan(tab.rescanning || tab.engine.rescan_busy()) {
        return;
    }
    tab.rescanning = true;
    let engine = Arc::clone(&tab.engine);
    let node = tab.selected.unwrap_or(tab.current_root);
    std::thread::spawn(move || {
        let _ = engine.rescan(node);
    });
}

fn breadcrumb(app: &mut DiamondApp, ui: &mut egui::Ui) {
    let Some(tab) = app.tabs.get(app.active.saturating_sub(1)) else {
        return;
    };
    let mut chain = Vec::new();
    let mut id = tab.current_root;
    loop {
        chain.push((id, tab.engine.name(id)));
        if id == tab.scan_root {
            break;
        }
        let Some(summary) = tab.engine.summary(id) else {
            break;
        };
        if summary.parent_id == 0 || summary.parent_id == id {
            break;
        }
        id = summary.parent_id;
    }
    chain.reverse();
    let mut jump = None;
    for (nid, name) in chain {
        if ui.button(format!("{name} ›")).clicked() {
            jump = Some(nid);
        }
    }
    if let Some(nid) = jump {
        if let Some(tab) = app.tabs.get_mut(app.active.saturating_sub(1)) {
            tab.current_root = nid;
            tab.generation += 1;
        }
    }
}

fn go_up(app: &mut DiamondApp) {
    if let Some(tab) = app.tabs.get_mut(app.active.saturating_sub(1)) {
        if tab.current_root != tab.scan_root {
            if let Some(s) = tab.engine.summary(tab.current_root) {
                tab.current_root = s.parent_id.max(1);
                tab.generation += 1;
            }
        }
    }
}

fn export_scan(app: &DiamondApp, json: bool) {
    let Some(tab) = app.tabs.get(app.active.saturating_sub(1)) else { return };
    let kids = tab.engine.children(tab.scan_root, 0, 10_000, true);
    let path = std::env::temp_dir().join(if json { "diamonddisk.json" } else { "diamonddisk.csv" });
    if json {
        let body = kids
            .iter()
            .map(|k| format!("{{\"name\":\"{}\",\"bytes\":{}}}", k.name.replace('"', ""), k.size))
            .collect::<Vec<_>>()
            .join(",");
        let _ = std::fs::write(path, format!("[{body}]"));
    } else {
        let mut s = String::from("path,allocated_bytes,type,flags\n");
        for k in kids {
            s.push_str(&format!("{},{},{},{}\n", k.name, k.size, if k.is_dir() { "dir" } else { "file" }, k.flags));
        }
        let _ = std::fs::write(path, s);
    }
}

fn receive_admin_engine(paths: &[String]) -> Option<crate::engine::Engine> {
    let exe = std::env::var("APPIMAGE")
        .ok()
        .or_else(|| std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "diamonddisk".into());
    let sock = format!("/tmp/diamonddisk-{}.sock", std::process::id());
    let _ = std::fs::remove_file(&sock);
    let sock_thread = sock.clone();
    let waiter = std::thread::spawn(move || {
        crate::helper::recv_admin_snapshot(&sock_thread, std::time::Duration::from_secs(600))
    });
    let _ = std::process::Command::new("pkexec")
        .arg(&exe)
        .arg("--helper-scan")
        .arg("--socket")
        .arg(&sock)
        .args(paths)
        .spawn();
    let fd = waiter.join().ok().flatten()?;
    let _ = std::fs::remove_file(&sock);
    crate::engine::Engine::from_fd(fd)
}

fn color_for(id: u32) -> Color32 {
    let h = id.wrapping_mul(2654435761);
    Color32::from_rgb((h >> 16) as u8 | 40, (h >> 8) as u8 | 40, h as u8 | 80)
}

fn draw_arc(painter: &egui::Painter, center: Pos2, radius: f32, arc: &crate::layout::ArcSeg, color: Color32) {
    let steps = 24;
    let mut pts = Vec::new();
    for i in 0..=steps {
        let t = arc.start + (arc.end - arc.start) * (i as f64 / steps as f64);
        pts.push(center + Vec2::new((t.cos() as f32) * radius * arc.outer as f32, (t.sin() as f32) * radius * arc.outer as f32));
    }
    for i in (0..=steps).rev() {
        let t = arc.start + (arc.end - arc.start) * (i as f64 / steps as f64);
        pts.push(center + Vec2::new((t.cos() as f32) * radius * arc.inner as f32, (t.sin() as f32) * radius * arc.inner as f32));
    }
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn apply_theme(ctx: &egui::Context, theme: &str) {
    match theme {
        "Light" => ctx.set_visuals(egui::Visuals::light()),
        "Dark" => ctx.set_visuals(egui::Visuals::dark()),
        _ => {}
    }
}

fn recents_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config/diamonddisk/recents.json")
}

fn load_recents() -> Vec<(String, String)> {
    std::fs::read_to_string(recents_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_recents(items: &[(String, String)]) {
    let p = recents_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string_pretty(items) {
        let _ = std::fs::write(p, json);
    }
}

fn load_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(path.into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, path.into());
        }
    }
    ctx.set_fonts(fonts);
}

pub fn poll_rescan_complete(app: &mut DiamondApp) {
    if let Some(tab) = app.tabs.get_mut(app.active.saturating_sub(1)) {
        if tab.rescanning && !tab.engine.rescan_busy() {
            tab.rescanning = false;
            tab.generation += 1;
        }
    }
}
