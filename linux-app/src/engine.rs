use scanner_core::ffi::{
    scanner_cancel, scanner_free, scanner_get_child_count, scanner_get_children,
    scanner_get_denied_nodes, scanner_get_full_path, scanner_get_node_name, scanner_get_node_summary,
    scanner_mark_deleted, scanner_open_mmap_fd, scanner_poll_live_preview, scanner_poll_progress,
    scanner_poll_rescan_progress, scanner_rescan_in_progress, scanner_rescan_node, scanner_search,
    scanner_start, NodeSummary, ScanConfig, ScanHandle,
};
use scanner_core::{FileNode, LivePreviewNode, ScanProgress};
use std::ffi::CString;
use std::sync::Mutex;

pub const FLAG_DIR: u16 = 1 << 0;
pub const FLAG_HIDDEN: u16 = 1 << 1;
pub const FLAG_VIRTUAL: u16 = 1 << 7;

#[derive(Clone, Debug)]
pub struct NodeItem {
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub flags: u16,
}

impl NodeItem {
    pub fn is_dir(&self) -> bool {
        self.flags & FLAG_DIR != 0
    }
    pub fn is_virtual(&self) -> bool {
        self.flags & FLAG_VIRTUAL != 0
    }
    pub fn is_hidden(&self) -> bool {
        self.flags & FLAG_HIDDEN != 0
    }
}

pub struct Engine {
    handle: *mut ScanHandle,
    lock: Mutex<()>,
}

unsafe impl Send for Engine {}
unsafe impl Sync for Engine {}

impl Engine {
    pub fn start(targets: &[String], excludes: &[String], threads: u8) -> Option<Self> {
        let c_targets: Vec<CString> = targets.iter().filter_map(|s| CString::new(s.as_str()).ok()).collect();
        let c_ex: Vec<CString> = excludes.iter().filter_map(|s| CString::new(s.as_str()).ok()).collect();
        let t_ptrs: Vec<*const std::os::raw::c_char> = c_targets.iter().map(|c| c.as_ptr()).collect();
        let e_ptrs: Vec<*const std::os::raw::c_char> = c_ex.iter().map(|c| c.as_ptr()).collect();
        let cfg = ScanConfig {
            target_paths: t_ptrs.as_ptr(),
            target_count: t_ptrs.len(),
            exclude_paths: e_ptrs.as_ptr(),
            exclude_count: e_ptrs.len(),
            thread_count: threads,
        };
        let handle = unsafe { scanner_start(&cfg) };
        if handle.is_null() {
            None
        } else {
            Some(Self {
                handle,
                lock: Mutex::new(()),
            })
        }
    }

    pub fn from_fd(fd: i32) -> Option<Self> {
        let handle = unsafe { scanner_open_mmap_fd(fd) };
        if handle.is_null() {
            None
        } else {
            Some(Self {
                handle,
                lock: Mutex::new(()),
            })
        }
    }

    pub fn progress(&self) -> ScanProgress {
        let mut p = ScanProgress::default();
        unsafe { scanner_poll_progress(self.handle, &mut p) };
        p
    }

    pub fn tree_arc(&self) -> std::sync::Arc<std::sync::RwLock<Option<scanner_core::tree::ScanTree>>> {
        let _g = self.lock.lock().unwrap();
        unsafe { (*self.handle).tree_arc() }
    }

    pub fn cancel(&self) {
        unsafe { scanner_cancel(self.handle) };
    }

    pub fn child_count(&self, parent: u32, hidden: bool) -> usize {
        let _g = self.lock.lock().unwrap();
        unsafe { scanner_get_child_count(self.handle, parent, hidden) }
    }

    pub fn children(&self, parent: u32, offset: u32, limit: u32, hidden: bool) -> Vec<NodeItem> {
        let _g = self.lock.lock().unwrap();
        let n = limit as usize;
        let mut nodes = vec![FileNode::default(); n];
        let mut ids = vec![0u32; n];
        let got = unsafe {
            scanner_get_children(
                self.handle,
                parent,
                offset,
                limit,
                hidden,
                nodes.as_mut_ptr(),
                ids.as_mut_ptr(),
            )
        };
        let mut out = Vec::with_capacity(got);
        for i in 0..got {
            out.push(NodeItem {
                id: ids[i],
                name: self.name(ids[i]),
                size: nodes[i].size_bytes,
                flags: nodes[i].flags,
            });
        }
        out
    }

    pub fn name(&self, id: u32) -> String {
        let mut buf = vec![0u8; 512];
        let n = unsafe { scanner_get_node_name(self.handle, id, buf.as_mut_ptr(), buf.len()) };
        let n = n.min(buf.len());
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    pub fn full_path(&self, id: u32) -> String {
        let mut buf = vec![0u8; 4096];
        let n = unsafe { scanner_get_full_path(self.handle, id, buf.as_mut_ptr(), buf.len()) };
        let n = n.min(buf.len());
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    pub fn summary(&self, id: u32) -> Option<NodeSummary> {
        let mut s = NodeSummary::default();
        if unsafe { scanner_get_node_summary(self.handle, id, &mut s) } {
            Some(s)
        } else {
            None
        }
    }

    pub fn search(&self, query: &str, min_size: u64, flags: u16, hidden: bool, max: u32) -> Vec<u32> {
        let q = CString::new(query).unwrap_or_else(|_| CString::new("").unwrap());
        let mut ids = vec![0u32; max as usize];
        let n = unsafe {
            scanner_search(
                self.handle,
                q.as_ptr(),
                min_size,
                flags,
                hidden,
                max,
                ids.as_mut_ptr(),
            )
        };
        ids.truncate(n);
        ids
    }

    pub fn mark_deleted(&self, id: u32) -> bool {
        unsafe { scanner_mark_deleted(self.handle, id) }
    }

    pub fn rescan(&self, id: u32) -> bool {
        unsafe { scanner_rescan_node(self.handle, id) }
    }

    pub fn rescan_progress(&self) -> (u64, u64, bool) {
        let mut p = scanner_core::ffi::RescanProgress::default();
        unsafe { scanner_poll_rescan_progress(self.handle, &mut p) };
        (p.files_scanned, p.bytes_scanned, p.running != 0)
    }

    pub fn rescan_busy(&self) -> bool {
        unsafe { scanner_rescan_in_progress(self.handle) }
    }

    pub fn denied(&self) -> Vec<u32> {
        let n = unsafe { scanner_get_denied_nodes(self.handle, 0, 0, std::ptr::null_mut()) };
        let mut ids = vec![0u32; n];
        if n > 0 {
            unsafe { scanner_get_denied_nodes(self.handle, 0, n as u32, ids.as_mut_ptr()) };
        }
        ids
    }

    pub fn live_preview(&self) -> Vec<(String, u8, u8, u64)> {
        let mut nodes = vec![LivePreviewNode::default(); 384];
        let mut names = vec![0u8; 48 * 1024];
        let n = unsafe {
            scanner_poll_live_preview(
                self.handle,
                nodes.as_mut_ptr(),
                nodes.len(),
                names.as_mut_ptr(),
                names.len(),
            )
        };
        let mut out = Vec::new();
        for node in nodes.iter().take(n) {
            let start = node.name_offset as usize;
            let end = start + node.name_len as usize;
            if end <= names.len() {
                let name = String::from_utf8_lossy(&names[start..end]).into_owned();
                out.push((name, node.depth, node.parent_idx, node.bytes));
            }
        }
        out
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { scanner_free(self.handle) };
        #[cfg(target_os = "linux")]
        unsafe {
            libc::malloc_trim(0);
        }
    }
}
