use crate::layout::middle_truncate;

pub fn visible_name(name: &str, mode: &str, max_chars: usize) -> String {
    match mode {
        "Tail" => {
            let chars: Vec<char> = name.chars().collect();
            if chars.len() <= max_chars {
                name.to_string()
            } else {
                format!("…{}", chars[chars.len() + 1 - max_chars..].iter().collect::<String>())
            }
        }
        "Scroll Name" => name.to_string(),
        _ => middle_truncate(name, max_chars),
    }
}

pub fn tree_indent(depth: usize, max_indent: usize) -> usize {
    depth.min(max_indent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_stays_pinned_and_middle_truncates() {
        assert!(crate::layout::size_column_label(false).len() >= 9);
        let name = visible_name("a-very-long-filename-example.bin", "Middle", 12);
        assert!(name.contains('…'));
        assert!(name.starts_with('a'));
        assert_eq!(tree_indent(14, 10), 10);
    }
}
