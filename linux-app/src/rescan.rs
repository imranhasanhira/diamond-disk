//! Preview→real handoff and rescan gating.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayKey {
    pub engine_id: u64,
    pub generation: u64,
    pub root: u32,
}

pub fn handoff_needs_reload(old: DisplayKey, new: DisplayKey) -> bool {
    old != new
}

pub fn ignore_duplicate_rescan(already_running: bool) -> bool {
    already_running
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_handoff_reloads_when_engine_changes() {
        let preview = DisplayKey {
            engine_id: 1,
            generation: 3,
            root: 1,
        };
        let real = DisplayKey {
            engine_id: 2,
            generation: 4,
            root: 1,
        };
        assert!(handoff_needs_reload(preview, real));
        assert!(!handoff_needs_reload(real, real));
    }

    #[test]
    fn rescan_ignores_second_start() {
        assert!(ignore_duplicate_rescan(true));
        assert!(!ignore_duplicate_rescan(false));
    }
}
