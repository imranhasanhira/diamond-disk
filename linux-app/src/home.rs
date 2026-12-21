//! Two-panel Home selection state. UI painting lives in `app`.

#[derive(Clone, Debug)]
pub struct VolumeBrief {
    pub id: String,
    pub name: String,
    pub used: u64,
}

pub fn scan_enabled(selected: &[String], focused: Option<&str>) -> bool {
    !selected.is_empty() || focused.is_some()
}

pub fn title(has_target: bool) -> &'static str {
    if has_target {
        "Ready to Scan"
    } else {
        "Select a Drive or Folder"
    }
}

pub fn target_label(chosen: &[VolumeBrief]) -> String {
    match chosen.len() {
        0 => String::new(),
        1 => chosen[0].name.clone(),
        n => format!("{n} Drives Selected"),
    }
}

pub fn chosen<'a>(
    volumes: &'a [VolumeBrief],
    selected: &[String],
    focused: Option<&str>,
) -> Vec<&'a VolumeBrief> {
    let sel: Vec<_> = volumes.iter().filter(|v| selected.iter().any(|s| s == &v.id)).collect();
    if !sel.is_empty() {
        return sel;
    }
    if let Some(f) = focused {
        if let Some(v) = volumes.iter().find(|v| v.id == f) {
            return vec![v];
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vols() -> Vec<VolumeBrief> {
        vec![
            VolumeBrief {
                id: "/".into(),
                name: "Root".into(),
                used: 10,
            },
            VolumeBrief {
                id: "/mnt/usb".into(),
                name: "USB".into(),
                used: 4,
            },
        ]
    }

    #[test]
    fn empty_disables_scan() {
        assert!(!scan_enabled(&[], None));
        assert_eq!(title(false), "Select a Drive or Folder");
    }

    #[test]
    fn focus_enables_without_checkbox() {
        let v = vols();
        assert!(scan_enabled(&[], Some("/")));
        let c = chosen(&v, &[], Some("/"));
        assert_eq!(target_label(&c.into_iter().cloned().collect::<Vec<_>>()), "Root");
    }

    #[test]
    fn multi_select_label() {
        let v = vols();
        let c: Vec<_> = chosen(&v, &["/".into(), "/mnt/usb".into()], Some("/"))
            .into_iter()
            .cloned()
            .collect();
        assert_eq!(target_label(&c), "2 Drives Selected");
    }
}
