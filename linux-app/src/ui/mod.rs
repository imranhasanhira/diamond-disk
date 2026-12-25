//! Complete Linux `egui` Care Suite UI screens matching macOS `SidebarSection` 1:1.

pub mod care_tools;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use egui::{Color32, Pos2, RichText, Sense, Stroke, Vec2};
use scanner_core::cleaner::{CleanResult, JunkCategory, LeftoversReport, TrashLeftoversResult};
use scanner_core::duplicates::DuplicateGroup;
use scanner_core::large_files::LargeFileEntry;
use scanner_core::platform::VolumeRecord;
use scanner_core::space_summary::{SpaceBubble, SpaceSummary};
use scanner_core::system::advisor::LocalAdvice;
use scanner_core::system::apps::AppsInventory;
use scanner_core::system::protection::ProtectionStatus;
use scanner_core::system::startup::StartupItem;

use crate::care::{
    ask_advisor, load_apps, load_protection, load_startup, persist_feedback, run_duplicates,
    run_junk_clean, run_junk_scan, run_large_files, run_leftovers_scan, run_space_summary,
    run_trash_leftovers, toggle_startup, url_allowed, CareWorker,
};
use crate::layout::{bubble_physics_layout, middle_truncate};
use crate::trash::move_to_trash;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarScreen {
    Volumes,
    SpaceMap,
    SmartScan,
    Cleanup,
    LargeFiles,
    Duplicates,
    Advisor,
    Speed,
    Apps,
    Protection,
    Feedback,
    Support,
}

impl SidebarScreen {
    pub fn label(self) -> &'static str {
        match self {
            Self::Volumes => "Volumes & Folders",
            Self::SpaceMap => "Space Map",
            Self::SmartScan => "Smart Scan",
            Self::Cleanup => "Cleanup",
            Self::LargeFiles => "Large Files",
            Self::Duplicates => "Duplicates",
            Self::Advisor => "Advisor",
            Self::Speed => "Speed",
            Self::Apps => "Applications",
            Self::Protection => "Protection",
            Self::Feedback => "Feedback",
            Self::Support => "Support",
        }
    }
}

pub struct Toast {
    pub text: String,
    pub is_error: bool,
    pub created: Instant,
}

pub struct CareUiState {
    pub screen: SidebarScreen,
    pub toasts: Vec<Toast>,

    pub space_summary: Option<SpaceSummary>,
    pub space_worker: Option<CareWorker<SpaceSummary>>,

    pub junk_cats: Option<Vec<JunkCategory>>,
    pub junk_selected: HashSet<String>,
    pub junk_worker: Option<CareWorker<Vec<JunkCategory>>>,
    pub clean_worker: Option<CareWorker<Result<CleanResult, String>>>,

    pub large_files: Option<Vec<LargeFileEntry>>,
    pub large_selected: HashSet<String>,
    pub large_min_mb: u64,
    pub large_custom_mb: String,
    pub large_sort_oldest: bool,
    pub large_filter: String,
    pub large_worker: Option<CareWorker<Vec<LargeFileEntry>>>,
    pub space_source: String,

    pub dupes: Option<Vec<DuplicateGroup>>,
    pub dupes_selected: HashSet<String>,
    pub dupes_worker: Option<CareWorker<Vec<DuplicateGroup>>>,

    pub advisor_q: String,
    pub advisor_res: Option<LocalAdvice>,

    pub startup_items: Option<Vec<StartupItem>>,

    pub apps_inv: Option<AppsInventory>,
    pub apps_query: String,
    pub apps_sort: u8, // 0=Size, 1=Name, 2=Updated, 3=Installed
    pub apps_tab: u8,  // 0=Installed, 1=Leftovers
    pub apps_worker: Option<CareWorker<AppsInventory>>,

    pub leftovers: Option<LeftoversReport>,
    pub leftovers_selected: HashSet<String>,
    pub leftovers_worker: Option<CareWorker<LeftoversReport>>,
    pub leftovers_trash_worker: Option<CareWorker<Result<TrashLeftoversResult, String>>>,

    pub protection: Option<ProtectionStatus>,

    pub feedback_kind: String,
    pub feedback_msg: String,
    pub feedback_email: String,
    pub feedback_rating: u8,
}

impl Default for CareUiState {
    fn default() -> Self {
        Self {
            screen: SidebarScreen::Volumes,
            toasts: Vec::new(),
            space_summary: None,
            space_worker: None,
            junk_cats: None,
            junk_selected: HashSet::new(),
            junk_worker: None,
            clean_worker: None,
            large_files: None,
            large_selected: HashSet::new(),
            large_min_mb: 500,
            large_custom_mb: "500".into(),
            large_sort_oldest: false,
            large_filter: "all".into(),
            large_worker: None,
            space_source: "~".into(),
            dupes: None,
            dupes_selected: HashSet::new(),
            dupes_worker: None,
            advisor_q: String::new(),
            advisor_res: None,
            startup_items: None,
            apps_inv: None,
            apps_query: String::new(),
            apps_sort: 0,
            apps_tab: 0,
            apps_worker: None,
            leftovers: None,
            leftovers_selected: HashSet::new(),
            leftovers_worker: None,
            leftovers_trash_worker: None,
            protection: None,
            feedback_kind: "idea".into(),
            feedback_msg: String::new(),
            feedback_email: String::new(),
            feedback_rating: 5,
        }
    }
}

impl CareUiState {
    pub fn toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.toasts.push(Toast {
            text: text.into(),
            is_error,
            created: Instant::now(),
        });
    }

    pub fn safe_reclaimable_bytes(&self) -> u64 {
        self.junk_cats
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|c| c.safe)
            .map(|c| c.size)
            .sum()
    }

    pub fn poll_workers(&mut self, fmt: &dyn Fn(u64) -> String) {
        if let Some(w) = &self.space_worker {
            if !w.is_running() {
                if let Some(res) = w.take_result() {
                    self.space_summary = Some(res);
                }
                self.space_worker = None;
            }
        }
        if let Some(w) = &self.junk_worker {
            if !w.is_running() {
                if let Some(cats) = w.take_result() {
                    self.junk_selected.clear();
                    for c in cats.iter().filter(|c| c.safe) {
                        self.junk_selected.insert(c.id.clone());
                    }
                    self.junk_cats = Some(cats);
                }
                self.junk_worker = None;
            }
        }
        if let Some(w) = &self.clean_worker {
            if !w.is_running() {
                if let Some(res) = w.take_result() {
                    match res {
                        Ok(r) => self.toast(format!("Freed {} ({} removed)", fmt(r.freed), r.removed), r.failed > 0),
                        Err(e) => self.toast(e, true),
                    }
                }
                self.clean_worker = None;
            }
        }
        if let Some(w) = &self.large_worker {
            if let Some(json) = w.poll_partial_json() {
                if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&json) {
                    let parsed: Vec<LargeFileEntry> = arr
                        .into_iter()
                        .filter_map(|v| {
                            let path = v.get("path")?.as_str()?.to_string();
                            let name = v.get("name")?.as_str()?.to_string();
                            let size = v.get("size")?.as_u64()?;
                            let modified_ms = v.get("modified").and_then(|x| x.as_u64()).unwrap_or(0);
                            let accessed_ms = v.get("accessed").and_then(|x| x.as_u64()).unwrap_or(0);
                            let kind = scanner_core::large_files::classify_kind(&name);
                            Some(LargeFileEntry {
                                path,
                                name,
                                size,
                                modified_ms,
                                accessed_ms,
                                kind,
                            })
                        })
                        .collect();
                    self.large_files = Some(parsed);
                }
            }
            if !w.is_running() {
                if let Some(list) = w.take_result() {
                    self.large_files = Some(list);
                }
                self.large_worker = None;
            }
        }
        if let Some(w) = &self.dupes_worker {
            if !w.is_running() {
                if let Some(groups) = w.take_result() {
                    self.dupes = Some(groups);
                }
                self.dupes_worker = None;
            }
        }
        if let Some(w) = &self.apps_worker {
            if !w.is_running() {
                if let Some(inv) = w.take_result() {
                    self.apps_inv = Some(inv);
                }
                self.apps_worker = None;
            }
        }
        if let Some(w) = &self.leftovers_worker {
            if !w.is_running() {
                if let Some(rep) = w.take_result() {
                    self.leftovers = Some(rep);
                }
                self.leftovers_worker = None;
            }
        }
        if let Some(w) = &self.leftovers_trash_worker {
            if !w.is_running() {
                if let Some(res) = w.take_result() {
                    match res {
                        Ok(r) => {
                            let removed: HashSet<String> = r
                                .outcomes
                                .iter()
                                .filter(|o| o.ok)
                                .map(|o| o.path.clone())
                                .collect();
                            if let Some(rep) = &mut self.leftovers {
                                rep.items.retain(|i| !removed.contains(&i.path));
                                rep.total_bytes = rep.items.iter().map(|i| i.size).sum();
                            }
                            self.leftovers_selected.clear();
                            self.toast(
                                format!("Moved {} item(s) to Trash ({} failed)", r.trashed, r.failed),
                                r.failed > 0,
                            );
                        }
                        Err(e) => self.toast(e, true),
                    }
                }
                self.leftovers_trash_worker = None;
            }
        }
        self.toasts.retain(|t| t.created.elapsed() < Duration::from_secs(4));
    }
}

pub fn render_drive_dock(
    ui: &mut egui::Ui,
    volumes: &[VolumeRecord],
    reclaimable: u64,
    fmt: &dyn Fn(u64) -> String,
) -> Option<String> {
    let mut clicked = None;
    ui.label(RichText::new("DRIVES").size(10.0).strong().weak());
    for v in volumes.iter().take(3) {
        let pct = if v.total_bytes > 0 {
            (v.used_bytes as f32 / v.total_bytes as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let resp = ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&v.display_name).size(11.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(fmt(v.used_bytes)).size(10.0).weak());
                });
            });
            let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(bar_rect, 2.5, ui.visuals().widgets.inactive.bg_fill);
            let used_w = bar_rect.width() * pct;
            let junk_frac = if v.mount_path == "/" && v.total_bytes > 0 {
                (reclaimable as f32 / v.total_bytes as f32).clamp(0.0, pct)
            } else {
                0.0
            };
            let junk_w = bar_rect.width() * junk_frac;
            let safe_w = (used_w - junk_w).max(0.0);
            if safe_w > 0.0 {
                painter.rect_filled(
                    egui::Rect::from_min_size(bar_rect.min, Vec2::new(safe_w, bar_rect.height())),
                    2.5,
                    Color32::from_rgb(14, 165, 233),
                );
            }
            if junk_w > 0.0 {
                painter.rect_filled(
                    egui::Rect::from_min_size(bar_rect.min + Vec2::new(safe_w, 0.0), Vec2::new(junk_w, bar_rect.height())),
                    2.5,
                    Color32::from_rgb(249, 115, 22),
                );
            }
        }).response.interact(Sense::click());
        if resp.clicked() {
            clicked = Some(v.mount_path.clone());
        }
    }
    if reclaimable > 0 {
        ui.label(RichText::new(format!("{} reclaimable", fmt(reclaimable))).size(10.5).color(Color32::from_rgb(249, 115, 22)));
    }
    clicked
}

pub fn render_toasts(state: &CareUiState, ctx: &egui::Context) {
    if state.toasts.is_empty() {
        return;
    }
    egui::Area::new(egui::Id::new("dd_toasts"))
        .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -16.0])
        .show(ctx, |ui| {
            for t in &state.toasts {
                let bg = if t.is_error {
                    Color32::from_rgb(185, 28, 28)
                } else {
                    Color32::from_rgb(30, 41, 59)
                };
                egui::Frame::NONE
                    .fill(bg)
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(&t.text).color(Color32::WHITE).size(12.5));
                    });
                ui.add_space(4.0);
            }
        });
}

const BUBBLE_PALETTE: &[Color32] = &[
    Color32::from_rgb(56, 189, 248),
    Color32::from_rgb(129, 140, 248),
    Color32::from_rgb(52, 211, 153),
    Color32::from_rgb(251, 191, 36),
    Color32::from_rgb(244, 114, 182),
    Color32::from_rgb(167, 139, 250),
];

pub fn render_bubble_physics(
    ui: &mut egui::Ui,
    bubbles: &[SpaceBubble],
    fmt: &dyn Fn(u64) -> String,
    mut on_click: impl FnMut(&SpaceBubble),
) {
    let avail = ui.available_size();
    let (rect, resp) = ui.allocate_exact_size(avail.max(Vec2::new(200.0, 200.0)), Sense::click());
    let painter = ui.painter_at(rect);
    let sizes: Vec<u64> = bubbles.iter().map(|b| b.size).collect();
    let layout = bubble_physics_layout(&sizes, rect.width() as f64, rect.height() as f64);
    let click_pos = if resp.clicked() { resp.interact_pointer_pos() } else { None };

    for (i, (b, (cx, cy, r))) in bubbles.iter().zip(layout.iter()).enumerate() {
        let center = rect.min + Vec2::new(*cx as f32, *cy as f32);
        let rad = *r as f32;
        let col = if b.kind == "other" {
            Color32::from_rgba_unmultiplied(148, 163, 184, 185)
        } else {
            BUBBLE_PALETTE[i % BUBBLE_PALETTE.len()]
        };
        painter.circle_filled(center, rad, col);
        painter.circle_stroke(center, rad, Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 110)));
        let label = middle_truncate(&b.name, ((rad / 4.2) as usize).max(6));
        painter.text(
            center - Vec2::new(0.0, 6.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional((rad * 0.22).clamp(10.0, 15.0)),
            Color32::WHITE,
        );
        painter.text(
            center + Vec2::new(0.0, 10.0),
            egui::Align2::CENTER_CENTER,
            fmt(b.size),
            egui::FontId::proportional((rad * 0.17).clamp(9.0, 12.0)),
            Color32::from_rgba_unmultiplied(255, 255, 255, 230),
        );
        if let Some(pos) = click_pos {
            if Pos2::new(pos.x, pos.y).distance(center) <= rad {
                on_click(b);
            }
        }
    }
}

fn fmt_short_date(ms: u64) -> String {
    if ms == 0 {
        return "—".into();
    }
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86_400);
    // Civil date from Unix epoch days (Howard Hinnant algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{yr:04}-{m:02}-{d:02}")
}

fn kind_bucket(kind: &str) -> &str {
    match kind {
        "video" | "archive" | "disk-image" | "installer" => kind,
        _ => "other",
    }
}

pub fn render_space_map(
    state: &mut CareUiState,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    volumes: &[VolumeRecord],
    fmt: &dyn Fn(u64) -> String,
) {
    let mut trigger_scan = false;
    ui.horizontal(|ui| {
        ui.heading("Space Map");
        let prev = state.space_source.clone();
        egui::ComboBox::from_id_salt("space_map_source")
            .selected_text(if state.space_source == "~" { "Home" } else { state.space_source.as_str() })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.space_source, "~".into(), "Home");
                for v in volumes {
                    ui.selectable_value(&mut state.space_source, v.mount_path.clone(), &v.display_name);
                }
            });
        if state.space_source != prev {
            trigger_scan = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let busy = state.space_worker.is_some();
            if ui.add_enabled(!busy, egui::Button::new("Rescan")).clicked() {
                trigger_scan = true;
            }
        });
    });
    ui.separator();
    if trigger_scan || (state.space_summary.is_none() && state.space_worker.is_none()) {
        let root_opt = if state.space_source == "~" {
            None
        } else {
            Some(std::path::PathBuf::from(&state.space_source))
        };
        state.space_worker = Some(CareWorker::spawn(ctx.clone(), move |t| {
            run_space_summary(None, root_opt.as_deref(), t)
        }));
    }
    if let Some(sum) = &state.space_summary {
        let children = sum.children.clone();
        egui::ScrollArea::horizontal().id_salt("space_chips").show(ui, |ui| {
            ui.horizontal(|ui| {
                for c in &children {
                    let badge = if c.reclaimable >= 50 * 1024 * 1024 {
                        format!("{} · {} (-{})", c.name, fmt(c.size), fmt(c.reclaimable))
                    } else {
                        format!("{} · {}", c.name, fmt(c.size))
                    };
                    if ui.small_button(badge).clicked() && c.kind != "other" {
                        let _ = open::that_detached(&c.path);
                    }
                }
            });
        });
        ui.separator();
        render_bubble_physics(ui, &children, fmt, |b| {
            if b.kind != "other" {
                let _ = open::that_detached(&b.path);
            }
        });
    } else {
        ui.spinner();
        ui.label("Mapping space…");
    }
}

pub fn render_smart_scan(state: &mut CareUiState, ui: &mut egui::Ui, ctx: &egui::Context, fmt: &dyn Fn(u64) -> String) {
    ui.heading("Smart Scan");
    ui.label("Run a combined offline check across junk, large files, duplicates, speed, apps, and protection.");
    ui.horizontal(|ui| {
        if ui.button("Run Smart Scan").clicked() {
            state.junk_worker = Some(CareWorker::spawn(ctx.clone(), run_junk_scan));
            let min_bytes = state.large_min_mb.max(10) * 1024 * 1024;
            state.large_worker = Some(CareWorker::spawn(ctx.clone(), move |t| run_large_files(None, min_bytes, t)));
            state.dupes_worker = Some(CareWorker::spawn(ctx.clone(), run_duplicates));
            state.apps_worker = Some(CareWorker::spawn(ctx.clone(), load_apps));
            state.startup_items = Some(load_startup());
            state.protection = Some(load_protection());
        }
        let safe_bytes = state.safe_reclaimable_bytes();
        if safe_bytes > 0 && state.clean_worker.is_none()
            && ui.button(format!("Clean Safe Junk ({})", fmt(safe_bytes))).clicked()
        {
            let ids: Vec<String> = state
                .junk_cats
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .filter(|c| c.safe)
                .map(|c| c.id.clone())
                .collect();
            if !ids.is_empty() {
                state.clean_worker = Some(CareWorker::spawn(ctx.clone(), move |t| run_junk_clean(&ids, t)));
            }
        }
        if (state.junk_worker.is_some() || state.large_worker.is_some() || state.dupes_worker.is_some())
            && ui.button("Cancel").clicked()
        {
            if let Some(w) = &state.junk_worker { w.cancel(); }
            if let Some(w) = &state.large_worker { w.cancel(); }
            if let Some(w) = &state.dupes_worker { w.cancel(); }
        }
    });
    ui.separator();
    ui.group(|ui| {
        ui.label(RichText::new("Cleanup").strong());
        ui.label(format!("{} safe reclaimable", fmt(state.safe_reclaimable_bytes())));
        if ui.button("Open Cleanup").clicked() {
            state.screen = SidebarScreen::Cleanup;
        }
    });
    ui.group(|ui| {
        ui.label(RichText::new("Large Files").strong());
        ui.label(format!("{} files found", state.large_files.as_ref().map(|v| v.len()).unwrap_or(0)));
        if ui.button("Open Large Files").clicked() {
            state.screen = SidebarScreen::LargeFiles;
        }
    });
    ui.group(|ui| {
        ui.label(RichText::new("Duplicates").strong());
        ui.label(format!("{} groups found", state.dupes.as_ref().map(|v| v.len()).unwrap_or(0)));
        if ui.button("Open Duplicates").clicked() {
            state.screen = SidebarScreen::Duplicates;
        }
    });
    if let Some(inv) = &state.apps_inv {
        ui.group(|ui| {
            ui.label(RichText::new("Applications").strong());
            ui.label(format!("{} installed apps", inv.apps.len()));
            if ui.button("Open Applications").clicked() {
                state.screen = SidebarScreen::Apps;
            }
        });
    }
    if let Some(p) = &state.protection {
        ui.group(|ui| {
            ui.label(RichText::new("Protection").strong());
            ui.label(format!("{} — Score {}/100", p.provider, p.score));
            if ui.button("Open Protection").clicked() {
                state.screen = SidebarScreen::Protection;
            }
        });
    }
}

pub fn render_cleanup(state: &mut CareUiState, ui: &mut egui::Ui, ctx: &egui::Context, fmt: &dyn Fn(u64) -> String) {
    ui.horizontal(|ui| {
        ui.heading("Cleanup");
        if ui.button("Rescan").clicked() {
            state.junk_worker = Some(CareWorker::spawn(ctx.clone(), run_junk_scan));
        }
    });
    ui.separator();
    if state.junk_cats.is_none() && state.junk_worker.is_none() {
        state.junk_worker = Some(CareWorker::spawn(ctx.clone(), run_junk_scan));
    }
    if let Some(w) = &state.junk_worker {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format!("Scanning: {}", w.phase()));
        });
    }
    if let Some(cats) = state.junk_cats.clone() {
        egui::ScrollArea::vertical().max_height(ui.available_height() - 48.0).show(ui, |ui| {
            for c in cats {
                let mut checked = state.junk_selected.contains(&c.id);
                let tag = if c.safe { "Safe" } else { "Review" };
                let label = format!("{} [{}] — {} ({} items)", c.name, tag, fmt(c.size), c.count);
                if ui.checkbox(&mut checked, label).changed() {
                    if checked { state.junk_selected.insert(c.id.clone()); } else { state.junk_selected.remove(&c.id); }
                }
            }
        });
        ui.separator();
        let can_clean = !state.junk_selected.is_empty() && state.clean_worker.is_none();
        if ui.add_enabled(can_clean, egui::Button::new("Clean Selected to Trash")).clicked() {
            let ids: Vec<String> = state.junk_selected.iter().cloned().collect();
            state.clean_worker = Some(CareWorker::spawn(ctx.clone(), move |t| run_junk_clean(&ids, t)));
        }
    }
}

pub fn render_large_files(
    state: &mut CareUiState,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    tree: Option<std::sync::Arc<std::sync::RwLock<Option<scanner_core::tree::ScanTree>>>>,
    fmt: &dyn Fn(u64) -> String,
) {
    ui.horizontal(|ui| {
        ui.heading("Large Files");
        for (label, mb) in [("50 MB", 50u64), ("100 MB", 100), ("250 MB", 250), ("500 MB", 500), ("1 GB", 1024), ("2 GB", 2048)] {
            if ui.selectable_label(state.large_min_mb == mb, label).clicked() {
                state.large_min_mb = mb;
                state.large_custom_mb = mb.to_string();
                state.large_files = None;
                let t_arc = tree.clone();
                state.large_worker = Some(CareWorker::spawn(ctx.clone(), move |t| run_large_files(t_arc, mb * 1024 * 1024, t)));
            }
        }
        ui.add(egui::TextEdit::singleline(&mut state.large_custom_mb).desired_width(54.0).hint_text("MB"));
        if ui.small_button("Apply").clicked() {
            if let Ok(mb) = state.large_custom_mb.trim().parse::<u64>() {
                let clamped = mb.clamp(10, 100_000);
                state.large_min_mb = clamped;
                state.large_custom_mb = clamped.to_string();
                state.large_files = None;
                let t_arc = tree.clone();
                state.large_worker = Some(CareWorker::spawn(ctx.clone(), move |t| run_large_files(t_arc, clamped * 1024 * 1024, t)));
            }
        }
        ui.selectable_value(&mut state.large_sort_oldest, false, "Largest");
        ui.selectable_value(&mut state.large_sort_oldest, true, "Oldest");
        if ui.button("Rescan").clicked() {
            let mb = state.large_min_mb;
            let t_arc = tree.clone();
            state.large_worker = Some(CareWorker::spawn(ctx.clone(), move |t| run_large_files(t_arc, mb * 1024 * 1024, t)));
        }
    });
    ui.horizontal(|ui| {
        for (id, label) in [("all", "All"), ("video", "Videos"), ("archive", "Archives"), ("disk-image", "Disk images"), ("installer", "Installers"), ("other", "Other")] {
            ui.selectable_value(&mut state.large_filter, id.into(), label);
        }
    });
    ui.separator();
    if state.large_files.is_none() && state.large_worker.is_none() {
        let mb = state.large_min_mb;
        let t_arc = tree;
        state.large_worker = Some(CareWorker::spawn(ctx.clone(), move |t| run_large_files(t_arc, mb * 1024 * 1024, t)));
    }
    if let Some(w) = &state.large_worker {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format!("{} · {} files checked · {} found · {}", w.phase(), w.done(), state.large_files.as_ref().map(|v| v.len()).unwrap_or(0), w.current()));
            if ui.button("Cancel").clicked() {
                w.cancel();
            }
        });
        ui.separator();
    }
    if let Some(files_all) = state.large_files.clone() {
        let mut files: Vec<LargeFileEntry> = files_all
            .into_iter()
            .filter(|f| state.large_filter == "all" || kind_bucket(f.kind) == state.large_filter)
            .collect();
        if state.large_sort_oldest {
            files.sort_by_key(|f| f.modified_ms);
        } else {
            files.sort_by_key(|f| std::cmp::Reverse(f.size));
        }
        egui::ScrollArea::vertical().max_height(ui.available_height() - 48.0).show(ui, |ui| {
            for f in files {
                ui.horizontal(|ui| {
                    let mut checked = state.large_selected.contains(&f.path);
                    if ui.checkbox(&mut checked, "").changed() {
                        if checked { state.large_selected.insert(f.path.clone()); } else { state.large_selected.remove(&f.path); }
                    }
                    ui.label(RichText::new(&f.name).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(fmt(f.size));
                        ui.label(RichText::new(fmt_short_date(f.modified_ms)).weak().size(11.0));
                        if ui.small_button("Reveal").clicked() {
                            if let Some(parent) = std::path::Path::new(&f.path).parent() {
                                let _ = open::that_detached(parent);
                            }
                        }
                    });
                });
            }
        });
        ui.separator();
        if ui.add_enabled(!state.large_selected.is_empty(), egui::Button::new("Move Selected to Trash")).clicked() {
            let mut ok = 0u64;
            let targets: Vec<String> = state.large_selected.drain().collect();
            for p in &targets {
                if move_to_trash(std::path::Path::new(p)).is_ok() {
                    ok += 1;
                }
            }
            if let Some(list) = &mut state.large_files {
                list.retain(|f| !targets.contains(&f.path));
            }
            state.toast(format!("Moved {ok} file(s) to Trash"), false);
        }
    }
}

pub fn render_duplicates(state: &mut CareUiState, ui: &mut egui::Ui, ctx: &egui::Context, fmt: &dyn Fn(u64) -> String) {
    ui.horizontal(|ui| {
        ui.heading("Duplicates");
        if ui.button("Rescan").clicked() {
            state.dupes_worker = Some(CareWorker::spawn(ctx.clone(), run_duplicates));
        }
        if ui.button("Keep Newest").clicked() {
            state.dupes_selected.clear();
            if let Some(groups) = &state.dupes {
                for g in groups {
                    let mut files = g.files.clone();
                    files.sort_by_key(|f| std::cmp::Reverse(f.modified_ms));
                    for f in files.into_iter().skip(1) {
                        state.dupes_selected.insert(f.path);
                    }
                }
            }
        }
        if ui.button("Keep Oldest").clicked() {
            state.dupes_selected.clear();
            if let Some(groups) = &state.dupes {
                for g in groups {
                    let mut files = g.files.clone();
                    files.sort_by_key(|f| f.modified_ms);
                    for f in files.into_iter().skip(1) {
                        state.dupes_selected.insert(f.path);
                    }
                }
            }
        }
    });
    ui.separator();
    if state.dupes.is_none() && state.dupes_worker.is_none() {
        state.dupes_worker = Some(CareWorker::spawn(ctx.clone(), run_duplicates));
    }
    if let Some(w) = &state.dupes_worker {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(w.phase());
        });
    }
    if let Some(groups) = state.dupes.clone() {
        egui::ScrollArea::vertical().max_height(ui.available_height() - 48.0).show(ui, |ui| {
            for g in groups {
                ui.label(RichText::new(format!("{} copies · {} each", g.files.len(), fmt(g.size))).strong());
                for f in g.files {
                    ui.horizontal(|ui| {
                        let mut checked = state.dupes_selected.contains(&f.path);
                        if ui.checkbox(&mut checked, format!("{} ({})", f.path, fmt_short_date(f.modified_ms))).changed() {
                            if checked { state.dupes_selected.insert(f.path.clone()); } else { state.dupes_selected.remove(&f.path); }
                        }
                        if ui.small_button("Reveal").clicked() {
                            if let Some(parent) = std::path::Path::new(&f.path).parent() {
                                let _ = open::that_detached(parent);
                            }
                        }
                    });
                }
            }
        });
        ui.separator();
        if ui.add_enabled(!state.dupes_selected.is_empty(), egui::Button::new("Move Selected to Trash")).clicked() {
            let mut ok = 0u64;
            for p in state.dupes_selected.drain() {
                if move_to_trash(std::path::Path::new(&p)).is_ok() {
                    ok += 1;
                }
            }
            state.toast(format!("Moved {ok} duplicate(s) to Trash"), false);
            state.dupes_worker = Some(CareWorker::spawn(ctx.clone(), run_duplicates));
        }
    }
}

pub fn render_advisor(state: &mut CareUiState, ui: &mut egui::Ui) {
    ui.heading("Advisor");
    ui.label("100% offline local guidance based on your latest scans.");
    ui.horizontal(|ui| {
        ui.text_edit_singleline(&mut state.advisor_q);
        if ui.button("Ask").clicked() || state.advisor_res.is_none() {
            state.advisor_res = Some(ask_advisor(&state.advisor_q));
        }
    });
    ui.separator();
    if let Some(adv) = &state.advisor_res {
        ui.label(&adv.answer);
        ui.add_space(8.0);
        for s in &adv.suggestions {
            ui.group(|ui| {
                ui.label(RichText::new(format!("{} — {}", s.verdict.to_uppercase(), s.path)).strong());
                ui.label(&s.reason);
                ui.label(RichText::new(s.action_hint).weak());
                let hint_low = format!("{} {}", s.path, s.reason).to_ascii_lowercase();
                let (btn_lbl, target) = if hint_low.contains("duplicate") {
                    ("Open Duplicates", SidebarScreen::Duplicates)
                } else if hint_low.contains("large") {
                    ("Open Large Files", SidebarScreen::LargeFiles)
                } else if hint_low.contains("app") || hint_low.contains(".desktop") {
                    ("Open Applications", SidebarScreen::Apps)
                } else {
                    ("Open Cleanup", SidebarScreen::Cleanup)
                };
                if ui.small_button(btn_lbl).clicked() {
                    state.screen = target;
                }
            });
        }
    }
}

pub fn render_speed(state: &mut CareUiState, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Speed");
        if ui.button("Refresh").clicked() || state.startup_items.is_none() {
            state.startup_items = Some(load_startup());
        }
    });
    ui.separator();
    if let Some(items) = state.startup_items.clone() {
        for item in items {
            ui.horizontal(|ui| {
                let mut on = item.enabled;
                if ui.add_enabled(item.can_toggle, egui::Checkbox::new(&mut on, format!("{} ({})", item.name, item.impact.as_str()))).changed() {
                    match toggle_startup(&item.id, on) {
                        Ok(updated) => {
                            state.startup_items = Some(updated);
                            state.toast("Updated startup item", false);
                        }
                        Err(e) => state.toast(e, true),
                    }
                }
                ui.label(RichText::new(&item.location).weak().size(11.0));
            });
        }
    }
}

pub fn render_apps(state: &mut CareUiState, ui: &mut egui::Ui, ctx: &egui::Context, fmt: &dyn Fn(u64) -> String) {
    ui.horizontal(|ui| {
        ui.heading("Applications");
        ui.selectable_value(&mut state.apps_tab, 0, "Installed Apps");
        if ui.selectable_value(&mut state.apps_tab, 1, "Leftovers & Migration").clicked()
            && state.leftovers.is_none()
            && state.leftovers_worker.is_none()
        {
            state.leftovers_worker = Some(CareWorker::spawn(ctx.clone(), run_leftovers_scan));
        }
    });
    ui.separator();

    if state.apps_tab == 1 {
        if let Some(w) = &state.leftovers_worker {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(w.phase());
            });
        }
        if let Some(rep) = state.leftovers.clone() {
            if rep.items.is_empty() {
                ui.label("No stale leftovers over 5 MB found.");
            } else {
                egui::ScrollArea::vertical().max_height(ui.available_height() - 48.0).show(ui, |ui| {
                    for item in rep.items {
                        let mut checked = state.leftovers_selected.contains(&item.path);
                        let lbl = format!("{} [Review] — {} · {}", item.name, fmt(item.size), item.reason);
                        if ui.checkbox(&mut checked, lbl).changed() {
                            if checked { state.leftovers_selected.insert(item.path.clone()); } else { state.leftovers_selected.remove(&item.path); }
                        }
                    }
                });
                ui.separator();
                if ui.add_enabled(!state.leftovers_selected.is_empty() && state.leftovers_trash_worker.is_none(), egui::Button::new("Move Selected to Trash")).clicked() {
                    let paths: Vec<String> = state.leftovers_selected.iter().cloned().collect();
                    state.leftovers_trash_worker = Some(CareWorker::spawn(ctx.clone(), move |t| run_trash_leftovers(&paths, t)));
                }
            }
        }
        return;
    }

    if state.apps_inv.is_none() && state.apps_worker.is_none() {
        state.apps_worker = Some(CareWorker::spawn(ctx.clone(), load_apps));
    }
    ui.horizontal(|ui| {
        ui.text_edit_singleline(&mut state.apps_query);
        ui.selectable_value(&mut state.apps_sort, 0, "Size");
        ui.selectable_value(&mut state.apps_sort, 1, "Name");
        ui.selectable_value(&mut state.apps_sort, 2, "Updated");
        ui.selectable_value(&mut state.apps_sort, 3, "Installed");
        if ui.button("Refresh").clicked() {
            state.apps_worker = Some(CareWorker::spawn(ctx.clone(), load_apps));
        }
    });
    if let Some(inv) = &state.apps_inv {
        let q = state.apps_query.to_lowercase();
        let mut apps: Vec<_> = inv
            .apps
            .iter()
            .filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q))
            .collect();
        match state.apps_sort {
            1 => apps.sort_by_key(|a| a.name.to_lowercase()),
            2 => apps.sort_by_key(|a| std::cmp::Reverse(a.updated_ms.unwrap_or(0))),
            3 => apps.sort_by_key(|a| std::cmp::Reverse(a.installed_ms.unwrap_or(0))),
            _ => apps.sort_by_key(|a| std::cmp::Reverse(a.size.unwrap_or(0))),
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for a in apps {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&a.name).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let pill = if a.uninstall_reason == Some("system") { "System" } else { "Package Manager" };
                        ui.label(RichText::new(pill).weak().size(11.0));
                        if let Some(sz) = a.size {
                            ui.label(fmt(sz));
                        }
                        if a.installed_ms.is_some() || a.updated_ms.is_some() {
                            let inst = a.installed_ms.map(fmt_short_date).unwrap_or_else(|| "—".into());
                            let upd = a.updated_ms.map(fmt_short_date).unwrap_or_else(|| "—".into());
                            ui.label(RichText::new(format!("Inst {inst} · Upd {upd}")).weak().size(11.0));
                        }
                    });
                });
            }
        });
    }
}

pub fn render_protection(state: &mut CareUiState, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Protection");
        if ui.button("Refresh").clicked() || state.protection.is_none() {
            state.protection = Some(load_protection());
        }
    });
    ui.separator();
    if let Some(p) = &state.protection {
        ui.label(RichText::new(format!("{} — Score {}/100", p.provider, p.score)).size(16.0).strong());
        for note in &p.notes {
            ui.label(format!("• {note}"));
        }
    }
}

pub fn render_feedback(state: &mut CareUiState, ui: &mut egui::Ui) {
    ui.heading("Feedback");
    ui.label("Feedback is saved locally on your computer (100% offline).");
    ui.horizontal(|ui| {
        for (tag, label) in [("idea", "Idea"), ("bug", "Bug"), ("love", "Love")] {
            ui.selectable_value(&mut state.feedback_kind, tag.into(), label);
        }
        ui.add_space(12.0);
        ui.label("Rating:");
        for star in 1u8..=5 {
            let lbl = if star <= state.feedback_rating { "★" } else { "☆" };
            if ui.selectable_label(star == state.feedback_rating, lbl).clicked() {
                state.feedback_rating = star;
            }
        }
    });
    ui.add(egui::TextEdit::multiline(&mut state.feedback_msg).desired_rows(6).hint_text("Write your feedback…"));
    ui.add(egui::TextEdit::singleline(&mut state.feedback_email).hint_text("Optional email"));
    if ui.button("Save Feedback Locally").clicked() {
        let email = if state.feedback_email.trim().is_empty() { None } else { Some(state.feedback_email.as_str()) };
        match persist_feedback(&state.feedback_kind, Some(state.feedback_rating), &state.feedback_msg, email, true) {
            Ok(res) => {
                state.toast(res.message, !res.ok);
                if res.ok { state.feedback_msg.clear(); }
            }
            Err(e) => state.toast(e, true),
        }
    }
}

pub fn render_support(ui: &mut egui::Ui) {
    ui.heading("Support");
    ui.label("DiamondDisk runs 100% offline. No telemetry or file data ever leaves your computer.");
    ui.add_space(8.0);
    ui.label(RichText::new("Troubleshooting").strong());
    ui.label("• Deleted items move to XDG Trash (~/.local/share/Trash) so you can restore them anytime.");
    ui.label("• Use your distribution package manager to uninstall system-managed applications.");
    if ui.button("Open Documentation").clicked() {
        let url = "https://github.com/imranhasanhira/diamond-disk";
        if url_allowed(url) {
            let _ = open::that_detached(url);
        }
    }
}
