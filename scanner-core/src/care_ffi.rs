//! Null-safe, panic-free (`catch_unwind`) C FFI surface for all DiamondDisk Care Suite features.
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use crate::care_task::{care_cache, CareProgress, CareTaskHandle};
use crate::cleaner::{clean_junk, reclaimable_bytes_for_path, scan_junk, scan_leftovers, trash_leftovers};
use crate::duplicates::find_duplicates;
use crate::ffi::ScanHandle;
use crate::json::JsonWriter;
use crate::large_files::find_large_files;
use crate::platform::trash::TrashCallback;
use crate::space_summary::build_space_summary;
use crate::system::advisor::local_advice;
use crate::system::apps::{list_installed_apps, uninstall_app};
use crate::system::feedback::{is_allowed_external_url, save_feedback};
use crate::system::protection::get_protection_status;
use crate::system::startup::{list_startup_items, set_startup_item};

fn cstr_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .ok()
        .map(str::to_string)
}

fn into_c_string(s: String) -> *mut c_char {
    let safe = if s.contains('\0') {
        s.replace('\0', "")
    } else {
        s
    };
    CString::new(safe)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn scanner_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        let _ = CString::from_raw(ptr);
    }
}

#[no_mangle]
pub unsafe extern "C" fn care_task_poll(
    handle: *const CareTaskHandle,
    out_progress: *mut CareProgress,
) -> u8 {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 3u8;
        }
        let p = (*handle).poll();
        if !out_progress.is_null() {
            *out_progress = p;
        }
        p.state
    }))
    .unwrap_or(3)
}

#[no_mangle]
pub unsafe extern "C" fn care_task_cancel(handle: *const CareTaskHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !handle.is_null() {
            (*handle).cancel();
        }
    }));
}

#[no_mangle]
pub unsafe extern "C" fn care_task_poll_partial_json(
    handle: *const CareTaskHandle,
    last_seen_gen: u64,
    out_gen: *mut u64,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        match (*handle).poll_partial_json(last_seen_gen) {
            Some((g, json)) => {
                if !out_gen.is_null() {
                    *out_gen = g;
                }
                into_c_string(json)
            }
            None => std::ptr::null_mut(),
        }
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_task_take_result_json(handle: *const CareTaskHandle) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        (*handle)
            .take_result_json()
            .map(into_c_string)
            .unwrap_or(std::ptr::null_mut())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_task_free(handle: *mut CareTaskHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !handle.is_null() {
            let _ = Box::from_raw(handle);
        }
    }));
}

#[no_mangle]
pub unsafe extern "C" fn care_start_junk_scan() -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let handle = CareTaskHandle::spawn(|progress| {
            let cats = scan_junk(progress);
            let mut w = JsonWriter::with_capacity(1024);
            w.begin_array();
            for c in cats {
                w.begin_object()
                    .kv_str("id", &c.id)
                    .kv_str("name", &c.name)
                    .kv_str("description", &c.description)
                    .kv_str("icon", &c.icon)
                    .kv_u64("size", c.size)
                    .kv_u64("count", c.count)
                    .kv_bool("safe", c.safe)
                    .kv_bool("permissionDenied", c.permission_denied)
                    .key("locations")
                    .begin_array();
                for l in c.locations {
                    w.str(&l);
                }
                w.end_array().end_object();
            }
            w.end_array();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_start_junk_clean(
    ids: *const *const c_char,
    count: usize,
    trash_cb: TrashCallback,
) -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let mut id_vec = Vec::new();
        if !ids.is_null() && count > 0 {
            let slice = std::slice::from_raw_parts(ids, count.min(64));
            for &p in slice {
                if let Some(s) = cstr_to_string(p) {
                    id_vec.push(s);
                }
            }
        }
        let handle = CareTaskHandle::spawn(move |progress| {
            let r = clean_junk(&id_vec, trash_cb, progress)?;
            let mut w = JsonWriter::new();
            w.begin_object()
                .kv_u64("freed", r.freed)
                .kv_u64("removed", r.removed)
                .kv_u64("failed", r.failed)
                .key("skipped")
                .begin_array();
            for s in r.skipped {
                w.str(&s);
            }
            w.end_array().end_object();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_start_space_summary(
    scan_handle: *const ScanHandle,
    root_path: *const c_char,
) -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        // Clone Arc synchronously BEFORE spawning worker so tab close never causes UAF.
        let tree_arc = if !scan_handle.is_null() {
            Some((*scan_handle).tree_arc())
        } else {
            None
        };
        let root_opt = cstr_to_string(root_path).filter(|s| !s.is_empty());
        let handle = CareTaskHandle::spawn(move |progress| {
            let sum = build_space_summary(
                tree_arc,
                root_opt.as_deref().map(Path::new),
                progress,
            );
            let mut w = JsonWriter::with_capacity(1024);
            w.begin_object()
                .kv_str("name", &sum.name)
                .kv_str("path", &sum.path)
                .kv_u64("size", sum.total_size)
                .kv_u64("reclaimable", sum.reclaimable)
                .key("children")
                .begin_array();
            for c in sum.children {
                w.begin_object()
                    .kv_str("name", &c.name)
                    .kv_str("path", &c.path)
                    .kv_u64("size", c.size)
                    .kv_str("kind", c.kind)
                    .kv_str("icon", c.icon)
                    .kv_u64("reclaimable", c.reclaimable)
                    .end_object();
            }
            w.end_array().end_object();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_start_large_files(
    scan_handle: *const ScanHandle,
    min_bytes: u64,
    max_results: u32,
) -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        // Clone Arc synchronously BEFORE spawning worker so tab close never causes UAF.
        let tree_arc = if !scan_handle.is_null() {
            Some((*scan_handle).tree_arc())
        } else {
            None
        };
        let handle = CareTaskHandle::spawn(move |progress| {
            let list = find_large_files(tree_arc, min_bytes, max_results as usize, progress);
            let mut w = JsonWriter::with_capacity(list.len() * 140 + 16);
            w.begin_array();
            for f in list {
                w.begin_object()
                    .kv_str("path", &f.path)
                    .kv_str("name", &f.name)
                    .kv_u64("size", f.size)
                    .kv_u64("modified", f.modified_ms)
                    .kv_u64("accessed", f.accessed_ms)
                    .kv_str("kind", f.kind)
                    .end_object();
            }
            w.end_array();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_start_duplicates(
    min_bytes: u64,
    max_groups: u32,
) -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let handle = CareTaskHandle::spawn(move |progress| {
            let groups = find_duplicates(min_bytes, max_groups as usize, progress);
            let mut w = JsonWriter::with_capacity(groups.len() * 256 + 16);
            w.begin_array();
            for g in groups {
                w.begin_object()
                    .kv_str("hash", &g.hash)
                    .kv_u64("size", g.size)
                    .key("files")
                    .begin_array();
                for f in g.files {
                    w.begin_object()
                        .kv_str("path", &f.path)
                        .kv_u64("modified", f.modified_ms)
                        .end_object();
                }
                w.end_array().end_object();
            }
            w.end_array();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_start_apps_list() -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let handle = CareTaskHandle::spawn(|progress| {
            let inv = list_installed_apps(progress);
            let mut w = JsonWriter::with_capacity(inv.apps.len() * 200 + 128);
            w.begin_object()
                .kv_u64("sumAppBytes", inv.sum_app_bytes)
                .kv_opt_u64("folderTotalBytes", inv.folder_total_bytes)
                .kv_u64("utilitiesBytes", inv.utilities_bytes)
                .kv_u64("unaccountedBytes", inv.unaccounted_bytes)
                .kv_u64("otherBytes", inv.other_bytes)
                .kv_bool("permissionDenied", inv.permission_denied)
                .key("apps")
                .begin_array();
            for a in inv.apps {
                w.begin_object()
                    .kv_str("id", &a.id)
                    .kv_str("name", &a.name)
                    .kv_opt_str("version", a.version.as_deref())
                    .kv_opt_str("publisher", a.publisher.as_deref())
                    .kv_opt_u64("size", a.size)
                    .kv_opt_u64("installed", a.installed_ms)
                    .kv_opt_u64("updated", a.updated_ms)
                    .kv_opt_u64("lastUsed", a.last_used_ms)
                    .kv_opt_str("path", a.path.as_deref())
                    .kv_opt_str("iconPath", a.icon_path.as_deref())
                    .kv_bool("canUninstall", a.can_uninstall)
                    .kv_opt_str("uninstallReason", a.uninstall_reason)
                    .end_object();
            }
            w.end_array().end_object();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_start_leftovers_scan() -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let handle = CareTaskHandle::spawn(|progress| {
            let rep = scan_leftovers(progress);
            let mut w = JsonWriter::with_capacity(rep.items.len() * 200 + 64);
            w.begin_object()
                .kv_u64("totalBytes", rep.total_bytes)
                .kv_bool("permissionDenied", rep.permission_denied)
                .key("items")
                .begin_array();
            for i in rep.items {
                w.begin_object()
                    .kv_str("path", &i.path)
                    .kv_str("name", &i.name)
                    .kv_str("kind", i.kind)
                    .kv_u64("size", i.size)
                    .kv_u64("lastModified", i.last_modified_ms)
                    .kv_str("reason", &i.reason)
                    .kv_bool("safe", i.safe)
                    .end_object();
            }
            w.end_array().end_object();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_trash_leftovers(
    paths: *const *const c_char,
    count: usize,
    trash_cb: TrashCallback,
) -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let mut path_vec = Vec::new();
        if !paths.is_null() && count > 0 {
            let slice = std::slice::from_raw_parts(paths, count.min(500));
            for &p in slice {
                if let Some(s) = cstr_to_string(p) {
                    path_vec.push(s);
                }
            }
        }
        let handle = CareTaskHandle::spawn(move |progress| {
            let r = trash_leftovers(&path_vec, trash_cb, progress)?;
            let mut w = JsonWriter::with_capacity(r.outcomes.len() * 120 + 64);
            w.begin_object()
                .kv_u64("trashed", r.trashed)
                .kv_u64("failed", r.failed)
                .key("outcomes")
                .begin_array();
            for o in r.outcomes {
                w.begin_object()
                    .kv_str("path", &o.path)
                    .kv_bool("ok", o.ok)
                    .kv_str("message", &o.message)
                    .end_object();
            }
            w.end_array().end_object();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_reclaimable_bytes_for_path(path: *const c_char) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(p) = cstr_to_string(path) else {
            return 0;
        };
        let Ok(cache) = care_cache().read() else {
            return 0;
        };
        reclaimable_bytes_for_path(Path::new(&p), &cache.junk_roots)
    }))
    .unwrap_or(0)
}

fn serialize_startup_items(items: Vec<crate::system::startup::StartupItem>) -> String {
    let mut w = JsonWriter::with_capacity(items.len() * 180 + 16);
    w.begin_array();
    for i in items {
        w.begin_object()
            .kv_str("id", &i.id)
            .kv_str("name", &i.name)
            .kv_str("command", &i.command)
            .kv_str("location", &i.location)
            .kv_bool("enabled", i.enabled)
            .kv_str("impact", i.impact.as_str())
            .kv_bool("canToggle", i.can_toggle)
            .kv_bool("needsAdmin", i.needs_admin)
            .end_object();
    }
    w.end_array();
    w.finish()
}

#[no_mangle]
pub unsafe extern "C" fn care_list_startup_json() -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| into_c_string(serialize_startup_items(list_startup_items()))))
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_set_startup_item(id: *const c_char, enabled: c_int) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(id_str) = cstr_to_string(id) else {
            return into_c_string(r#"{"error":"Invalid startup id"}"#.to_string());
        };
        match set_startup_item(&id_str, enabled != 0) {
            Ok(items) => into_c_string(serialize_startup_items(items)),
            Err(msg) => {
                let mut w = JsonWriter::new();
                w.begin_object().kv_str("error", &msg).end_object();
                into_c_string(w.finish())
            }
        }
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_uninstall_app(
    id: *const c_char,
    trash_cb: TrashCallback,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(id_str) = cstr_to_string(id) else {
            return into_c_string(r#"{"ok":false,"message":"Invalid application id"}"#.to_string());
        };
        let (ok, message) = uninstall_app(&id_str, trash_cb);
        let mut w = JsonWriter::new();
        w.begin_object()
            .kv_bool("ok", ok)
            .kv_str("message", &message)
            .end_object();
        into_c_string(w.finish())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_get_protection_json() -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let st = get_protection_status();
        let mut w = JsonWriter::new();
        w.begin_object()
            .kv_str("provider", &st.provider)
            .kv_bool("enabled", st.enabled)
            .kv_opt_bool("realtime", st.realtime)
            .kv_opt_bool("firewall", st.firewall)
            .kv_opt_u64("definitionsUpdated", st.definitions_updated_ms)
            .kv_opt_u64("lastScan", st.last_scan_ms)
            .kv_u64("score", st.score as u64)
            .key("notes")
            .begin_array();
        for n in st.notes {
            w.str(&n);
        }
        w.end_array().end_object();
        into_c_string(w.finish())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_local_advice_json(question: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let q = cstr_to_string(question).unwrap_or_default();
        let adv = local_advice(&q);
        let mut w = JsonWriter::with_capacity(512);
        w.begin_object()
            .kv_str("answer", &adv.answer)
            .key("suggestions")
            .begin_array();
        for s in adv.suggestions {
            w.begin_object()
                .kv_str("path", &s.path)
                .kv_str("verdict", s.verdict)
                .kv_str("reason", &s.reason)
                .kv_str("actionHint", s.action_hint)
                .end_object();
        }
        w.end_array().end_object();
        into_c_string(w.finish())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_save_feedback_json(
    kind: *const c_char,
    rating: u8,
    message: *const c_char,
    email: *const c_char,
    include_sys: c_int,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let k = cstr_to_string(kind).unwrap_or_default();
        let m = cstr_to_string(message).unwrap_or_default();
        let e = cstr_to_string(email);
        let r = if (1..=5).contains(&rating) { Some(rating) } else { None };
        match save_feedback(&k, r, &m, e.as_deref(), include_sys != 0) {
            Ok(res) => {
                let mut w = JsonWriter::new();
                w.begin_object()
                    .kv_bool("ok", res.ok)
                    .kv_opt_str("savedPath", res.saved_path.as_deref())
                    .kv_opt_str("mailtoUrl", res.mailto_url.as_deref())
                    .kv_str("message", &res.message)
                    .end_object();
                into_c_string(w.finish())
            }
            Err(err) => {
                let mut w = JsonWriter::new();
                w.begin_object()
                    .kv_bool("ok", false)
                    .kv_str("message", &err)
                    .end_object();
                into_c_string(w.finish())
            }
        }
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_is_allowed_external_url(url: *const c_char) -> u8 {
    catch_unwind(AssertUnwindSafe(|| {
        cstr_to_string(url)
            .map(|s| if is_allowed_external_url(&s) { 1 } else { 0 })
            .unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn care_list_local_snapshots_json(mount_path: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let mp = cstr_to_string(mount_path).unwrap_or_else(|| "/".to_string());
        let rep = crate::system::snapshots::list_local_snapshots(&mp);
        let mut w = JsonWriter::with_capacity(512);
        w.begin_object()
            .kv_opt_str("skippedReason", rep.skipped_reason.as_deref())
            .key("snapshots")
            .begin_array();
        for s in rep.snapshots {
            w.begin_object()
                .kv_str("name", &s.name)
                .kv_str("owner", &s.owner)
                .kv_str("kind", s.kind)
                .end_object();
        }
        w.end_array().key("systemReservedNotes").begin_array();
        for n in rep.system_reserved_notes {
            w.str(&n);
        }
        w.end_array().end_object();
        into_c_string(w.finish())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_get_whitelist_json() -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let mut w = JsonWriter::with_capacity(256);
        match crate::cleaner::load_whitelist() {
            Ok(wl) => {
                w.begin_object().kv_bool("ok", true).key("categories").begin_array();
                for c in wl.categories {
                    w.str(&c);
                }
                w.end_array().key("paths").begin_array();
                for p in wl.paths {
                    w.str(&p.to_string_lossy());
                }
                w.end_array().end_object();
            }
            Err(err) => {
                w.begin_object().kv_bool("ok", false).kv_str("error", &err).end_object();
            }
        }
        into_c_string(w.finish())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_add_whitelist_entry(entry: *const c_char) -> u8 {
    catch_unwind(AssertUnwindSafe(|| {
        cstr_to_string(entry)
            .and_then(|s| crate::cleaner::add_whitelist_entry(&s).ok())
            .map(|_| 1)
            .unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn care_remove_whitelist_entry(entry: *const c_char) -> u8 {
    catch_unwind(AssertUnwindSafe(|| {
        cstr_to_string(entry)
            .and_then(|s| crate::cleaner::remove_whitelist_entry(&s).ok())
            .map(|_| 1)
            .unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn care_get_operation_history_json(limit: u32) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        into_c_string(crate::cleaner::read_history_json(limit as usize))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_clear_operation_history() -> u8 {
    catch_unwind(AssertUnwindSafe(|| {
        if crate::cleaner::clear_history().is_ok() { 1 } else { 0 }
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn care_inspect_worktree_json(path: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(p) = cstr_to_string(path) else {
            return std::ptr::null_mut();
        };
        let r = crate::system::worktrees::inspect_worktree(Path::new(&p));
        let mut w = JsonWriter::with_capacity(256);
        w.begin_object()
            .kv_str("path", &r.path)
            .kv_str("branch", &r.branch)
            .kv_str("localState", &r.local_state)
            .kv_str("remoteState", &r.remote_state)
            .kv_str("verdict", &r.verdict)
            .kv_bool("safeToReview", r.safe_to_review)
            .end_object();
        into_c_string(w.finish())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_list_maintenance_tasks_json() -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let mut w = JsonWriter::with_capacity(256);
        w.begin_array();
        for t in crate::system::maintenance::list_maintenance_tasks() {
            w.begin_object()
                .kv_str("id", t.id)
                .kv_str("name", t.name)
                .kv_str("description", t.description)
                .end_object();
        }
        w.end_array();
        into_c_string(w.finish())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_run_maintenance_task_json(id: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(task_id) = cstr_to_string(id) else {
            return std::ptr::null_mut();
        };
        let mut w = JsonWriter::with_capacity(256);
        match crate::system::maintenance::run_maintenance_tasks(&[task_id]) {
            Ok(results) => {
                w.begin_array();
                for r in results {
                    w.begin_object()
                        .kv_str("id", r.id)
                        .kv_str("name", r.name)
                        .kv_str("status", r.status.as_str())
                        .kv_str("message", &r.message)
                        .end_object();
                }
                w.end_array();
            }
            Err(err) => {
                w.begin_array()
                    .begin_object()
                    .kv_str("id", "error")
                    .kv_str("name", "Maintenance")
                    .kv_str("status", "skipped")
                    .kv_str("message", &err)
                    .end_object()
                    .end_array();
            }
        }
        into_c_string(w.finish())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_start_purge_scan() -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let handle = CareTaskHandle::spawn(|progress| {
            let res = crate::cleaner::scan_purge_artifacts(None, progress);
            let mut w = JsonWriter::with_capacity(1024);
            w.begin_object()
                .kv_u64("totalBytes", res.total_bytes)
                .key("items")
                .begin_array();
            for i in res.items {
                w.begin_object()
                    .kv_str("projectPath", &i.project_path)
                    .kv_str("path", &i.path)
                    .kv_str("kind", i.kind)
                    .kv_u64("size", i.size)
                    .kv_u64("lastModifiedMs", i.last_modified_ms)
                    .kv_bool("recent", i.recent)
                    .kv_bool("selectedByDefault", i.selected_by_default)
                    .end_object();
            }
            w.end_array().end_object();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_start_installers_scan() -> *mut CareTaskHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let handle = CareTaskHandle::spawn(|progress| {
            let items = crate::cleaner::scan_installers(progress);
            let mut w = JsonWriter::with_capacity(1024);
            w.begin_array();
            for i in items {
                w.begin_object()
                    .kv_str("path", &i.path)
                    .kv_str("name", &i.name)
                    .kv_str("source", &i.source)
                    .kv_u64("size", i.size)
                    .kv_u64("modifiedMs", i.modified_ms)
                    .kv_bool("selectedByDefault", i.selected_by_default)
                    .end_object();
            }
            w.end_array();
            Ok(w.finish())
        });
        Box::into_raw(Box::new(handle))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn care_inspect_app_removal_json(id: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(app_id) = cstr_to_string(id) else {
            return std::ptr::null_mut();
        };
        let Some(plan) = crate::system::apps::inspect_app_removal(&app_id) else {
            return std::ptr::null_mut();
        };
        let mut w = JsonWriter::with_capacity(512);
        w.begin_object()
            .kv_str("appId", &plan.app_id)
            .kv_str("appName", &plan.app_name)
            .kv_bool("isRunning", plan.is_running)
            .kv_opt_str("packageManagerCmd", plan.package_manager_cmd.as_deref())
            .key("items")
            .begin_array();
        for item in plan.items {
            w.begin_object()
                .kv_str("path", &item.path)
                .kv_str("kind", item.kind)
                .kv_u64("size", item.size)
                .kv_bool("selectedByDefault", item.selected_by_default)
                .kv_str("reason", &item.reason)
                .end_object();
        }
        w.end_array().key("configRefs").begin_array();
        for r in plan.config_refs {
            w.begin_object()
                .kv_str("file", &r.file)
                .kv_u64("lineNumber", r.line_number as u64)
                .kv_str("snippet", &r.snippet)
                .end_object();
        }
        w.end_array().end_object();
        into_c_string(w.finish())
    }))
    .unwrap_or(std::ptr::null_mut())
}
