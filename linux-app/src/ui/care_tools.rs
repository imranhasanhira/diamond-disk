//! Shared egui UI panels for Planning 009 care depth, safety controls, and developer tools.

use egui::Ui;

#[allow(dead_code)]
pub fn render_cleanup_history(ui: &mut Ui, entries: &[(String, String, u64)]) -> bool {
    let mut clear_clicked = false;
    ui.heading("Cleanup History");
    if ui.button("Clear History").clicked() {
        clear_clicked = true;
    }
    if entries.is_empty() {
        ui.label("No cleanup operations recorded yet.");
    } else {
        for (op, summary, freed) in entries {
            ui.horizontal(|ui| {
                ui.strong(op);
                ui.label(summary);
                ui.label(format!("{:.1} MB", *freed as f64 / (1024.0 * 1024.0)));
            });
        }
    }
    clear_clicked
}

#[allow(dead_code)]
pub fn render_protected_paths(
    ui: &mut Ui,
    paths: &[String],
    input: &mut String,
) -> (Option<String>, Option<String>) {
    let mut add = None;
    let mut remove = None;
    ui.strong("Protected Paths");
    for p in paths {
        ui.horizontal(|ui| {
            ui.monospace(p);
            if ui.small_button("Remove").clicked() {
                remove = Some(p.clone());
            }
        });
    }
    ui.horizontal(|ui| {
        ui.text_edit_singleline(input);
        if ui.button("Add").clicked() && !input.trim().is_empty() {
            add = Some(input.trim().to_string());
            input.clear();
        }
    });
    (add, remove)
}

#[allow(dead_code)]
pub fn render_system_maintenance(
    ui: &mut Ui,
    tasks: &[(String, String, String)],
) -> Option<String> {
    let mut run_id = None;
    ui.strong("System Maintenance");
    for (id, name, desc) in tasks {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.strong(name);
                ui.small(desc);
            });
            if ui.small_button("Run").clicked() {
                run_id = Some(id.clone());
            }
        });
    }
    run_id
}

#[allow(dead_code)]
pub fn render_worktree_inspector(ui: &mut Ui, verdict: &str, detail: &str) {
    ui.strong("Git Worktree Inspector");
    ui.label(verdict);
    ui.small(detail);
}

#[allow(dead_code)]
pub fn render_uninstall_review(ui: &mut Ui, app_name: &str) -> bool {
    ui.heading(format!("Uninstall Review — {app_name}"));
    ui.small("User-data caches, browser profiles, VM libraries, and shared folders are kept by default.");
    ui.button("Move Selected to Trash").clicked()
}

#[allow(dead_code)]
pub fn render_project_artifacts_card(ui: &mut Ui) {
    ui.strong("Project Artifacts");
}

#[allow(dead_code)]
pub fn render_installers_card(ui: &mut Ui) {
    ui.strong("Installers");
}

#[allow(dead_code)]
pub fn render_storage_insights_card(ui: &mut Ui) {
    ui.strong("Storage Insights");
}

#[allow(dead_code)]
pub fn render_skipped_folders_badge(ui: &mut Ui, count: usize) {
    if count > 0 {
        ui.colored_label(egui::Color32::from_rgb(245, 158, 11), format!("Skipped Folders ({count})"));
    }
}

#[allow(dead_code)]
pub fn render_matches_only_toggle(ui: &mut Ui, matches_only: &mut bool) {
    ui.checkbox(matches_only, "Matches Only");
}
