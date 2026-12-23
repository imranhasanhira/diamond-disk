//! Pure layout math for the four visualizations. Tests live in `viz`.

#[derive(Clone, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn squarify(sizes: &[f64], x: f32, y: f32, w: f32, h: f32) -> Vec<Rect> {
    let n = sizes.len();
    if n == 0 || w <= 0.0 || h <= 0.0 {
        return vec![Rect { x, y, w: 0.0, h: 0.0 }; n];
    }
    let total: f64 = sizes.iter().sum();
    if total <= 0.0 || !total.is_finite() {
        return vec![Rect { x, y, w: 0.0, h: 0.0 }; n];
    }
    let scale = (w as f64 * h as f64) / total;
    let areas: Vec<f64> = sizes.iter().map(|s| s * scale).collect();
    let mut out = vec![Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; n];
    let mut cx = x as f64;
    let mut cy = y as f64;
    let mut cw = w as f64;
    let mut ch = h as f64;
    let mut start = 0usize;
    while start < n {
        let short = cw.min(ch);
        if short <= 0.0 {
            break;
        }
        let mut end = start + 1;
        let mut row_sum = areas[start];
        let mut row_min = areas[start];
        let mut row_max = areas[start];
        let mut best = worst(row_sum, row_min, row_max, short);
        while end < n {
            let a = areas[end];
            let cand = worst(row_sum + a, row_min.min(a), row_max.max(a), short);
            if cand > best {
                break;
            }
            best = cand;
            row_sum += a;
            row_min = row_min.min(a);
            row_max = row_max.max(a);
            end += 1;
        }
        if cw >= ch {
            let col_w = (row_sum / ch).min(cw);
            let mut iy = cy;
            for i in start..end {
                let ih = if row_sum > 0.0 { ch * areas[i] / row_sum } else { 0.0 };
                out[i] = Rect {
                    x: cx as f32,
                    y: iy as f32,
                    w: col_w as f32,
                    h: ih as f32,
                };
                iy += ih;
            }
            cx += col_w;
            cw -= col_w;
        } else {
            let row_h = (row_sum / cw).min(ch);
            let mut ix = cx;
            for i in start..end {
                let iw = if row_sum > 0.0 { cw * areas[i] / row_sum } else { 0.0 };
                out[i] = Rect {
                    x: ix as f32,
                    y: cy as f32,
                    w: iw as f32,
                    h: row_h as f32,
                };
                ix += iw;
            }
            cy += row_h;
            ch -= row_h;
        }
        start = end;
    }
    out
}

fn worst(sum: f64, min_a: f64, max_a: f64, side: f64) -> f64 {
    let s2 = sum * sum;
    let side2 = side * side;
    if min_a <= 0.0 || s2 <= 0.0 {
        return f64::INFINITY;
    }
    (side2 * max_a / s2).max(s2 / (side2 * min_a))
}

#[derive(Clone, Debug)]
pub struct ArcSeg {
    pub start: f64,
    pub end: f64,
    pub inner: f64,
    pub outer: f64,
    pub node_id: u32,
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub aggregate: bool,
}

pub const CENTER_R: f64 = 0.24;

pub fn sunburst_arcs(children: &[(u32, String, u64, bool)], total: u64) -> Vec<ArcSeg> {
    if total == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cursor = 0.0;
    let ring_w = (1.0 - CENTER_R) / 5.0;
    let min_sweep = (1.2 * std::f64::consts::PI) / 180.0;
    let mut agg = 0u64;
    let mut agg_n = 0usize;
    for (id, name, size, is_dir) in children {
        if *size == 0 {
            continue;
        }
        let sweep = (2.0 * std::f64::consts::PI) * (*size as f64 / total as f64);
        if sweep < min_sweep {
            agg += size;
            agg_n += 1;
            continue;
        }
        out.push(ArcSeg {
            start: cursor,
            end: cursor + sweep,
            inner: CENTER_R,
            outer: CENTER_R + ring_w,
            node_id: *id,
            name: name.clone(),
            size: *size,
            is_dir: *is_dir,
            aggregate: false,
        });
        cursor += sweep;
    }
    if agg_n > 0 {
        out.push(ArcSeg {
            start: cursor,
            end: 2.0 * std::f64::consts::PI,
            inner: CENTER_R,
            outer: CENTER_R + ring_w,
            node_id: 0,
            name: format!("Smaller items ({agg_n})"),
            size: agg,
            is_dir: false,
            aggregate: true,
        });
    }
    out
}

pub fn icicle_row(children: &[(u32, String, u64)], total: u64, width: f64) -> Vec<(f64, f64, u32, String, u64)> {
    if total == 0 || width <= 0.0 {
        return Vec::new();
    }
    let mut x = 0.0;
    let mut out = Vec::new();
    for (id, name, size) in children {
        if *size == 0 {
            continue;
        }
        let w = width * (*size as f64 / total as f64);
        out.push((x, x + w, *id, name.clone(), *size));
        x += w;
    }
    out
}

pub fn pack_circles(sizes: &[f64]) -> Vec<(f64, f64, f64)> {
    let n = sizes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut c: Vec<(f64, f64, f64)> = sizes
        .iter()
        .map(|s| (0.0, 0.0, s.max(0.0).sqrt().max(0.001)))
        .collect();
    c[0].0 = 0.0;
    c[0].1 = 0.0;
    if n == 1 {
        return c;
    }
    c[0].0 = -c[1].2;
    c[1].0 = c[0].2;
    for i in 2..n {
        c[i].0 = c[i - 1].0 + c[i - 1].2 + c[i].2;
        c[i].1 = 0.0;
    }
    c
}

/// Deterministic spring-packed Bubble Physics layout for Space Map and Analyzer visualization.
pub fn bubble_physics_layout(sizes: &[u64], width: f64, height: f64) -> Vec<(f64, f64, f64)> {
    if sizes.is_empty() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let max_size = sizes.iter().copied().max().unwrap_or(1).max(1) as f64;
    let base_r = width.min(height) * 0.16;
    let cx = width * 0.5;
    let cy = height * 0.5;
    let golden = 2.399_963_229_728_653_f64;

    let mut out: Vec<(f64, f64, f64)> = sizes
        .iter()
        .enumerate()
        .map(|(i, &sz)| {
            let frac = (sz as f64 / max_size).max(0.05).sqrt();
            let r = (base_r * frac).max(18.0);
            let dist = if i == 0 {
                0.0
            } else {
                r * 0.9 + (i as f64).sqrt() * base_r * 0.55
            };
            let angle = (i as f64) * golden;
            (cx + angle.cos() * dist, cy + angle.sin() * dist, r)
        })
        .collect();

    for _ in 0..18 {
        let snap = out.clone();
        for (i, item) in out.iter_mut().enumerate() {
            let (mut xi, mut yi, ri) = *item;
            xi += (cx - xi) * 0.04;
            yi += (cy - yi) * 0.04;
            for (j, &(xj, yj, rj)) in snap.iter().enumerate() {
                if i == j {
                    continue;
                }
                let mut dx = xi - xj;
                let mut dy = yi - yj;
                let mut dist = (dx * dx + dy * dy).sqrt();
                let min_dist = ri + rj + 6.0;
                if dist < min_dist {
                    if dist < 0.001 {
                        dx = 1.0;
                        dy = 0.0;
                        dist = 1.0;
                    }
                    let push = (min_dist - dist) * 0.35;
                    xi += dx / dist * push;
                    yi += dy / dist * push;
                }
            }
            let max_x = (width - ri - 6.0).max(ri + 6.0);
            let max_y = (height - ri - 6.0).max(ri + 6.0);
            xi = xi.clamp(ri + 6.0, max_x);
            yi = yi.clamp(ri + 6.0, max_y);
            *item = (xi, yi, ri);
        }
    }
    out
}

pub fn footer_scanning(files: u64, bytes: u64, fmt: impl Fn(u64) -> String) -> String {
    format!("{} files · {}", files, fmt(bytes))
}

pub fn footer_folder(items: u32, bytes: u64, fmt: impl Fn(u64) -> String) -> String {
    format!("{} items · {}", items, fmt(bytes))
}

pub fn middle_truncate(name: &str, max_chars: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max_chars || max_chars < 3 {
        return name.to_string();
    }
    let keep = max_chars - 1;
    let head = keep.div_ceil(2);
    let tail = keep / 2;
    format!(
        "{}…{}",
        chars[..head].iter().collect::<String>(),
        chars[chars.len() - tail..].iter().collect::<String>()
    )
}

pub fn size_column_label(binary: bool) -> &'static str {
    if binary {
        "999.99 GiB"
    } else {
        "999.99 GB"
    }
}
