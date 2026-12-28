//! 自适应色板扩展 — 声明色板为锚点，超出长度时按感知色差生成不重复的尾色。
//!
//! 业界常用两类做法：有序/量化数据用连续色阶（无限值域自动映射），无序
//! 类目数据用生成式色板（Glasbey / 黄金角 OKLCH 序列）。本模块提供后者：
//! 已有色值原样保留，超出部分在 OKLCH 感知空间中按黄金角展开并用 OKLab
//! 距离去重，保证「声明 3 色、数据 4 项」时第 4 项不会回绕成第 1 项。
//! 生成只依赖锚点与前序结果，前缀稳定（增加后续项不改变已生成颜色）。

use crate::color::Rgba;

/// 归一化 OKLab 颜色
#[derive(Clone, Copy, Debug)]
struct Oklab {
    l: f64,
    a: f64,
    b: f64,
}

impl Oklab {
    fn distance(self, other: Self) -> f64 {
        let dl = self.l - other.l;
        let da = self.a - other.a;
        let db = self.b - other.b;
        (dl * dl + da * da + db * db).sqrt()
    }
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn rgb_to_oklab(rgba: Rgba) -> Oklab {
    let r = srgb_to_linear(rgba.r as f64 / 255.0);
    let g = srgb_to_linear(rgba.g as f64 / 255.0);
    let b = srgb_to_linear(rgba.b as f64 / 255.0);
    let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
    let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
    let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();
    Oklab {
        l: 0.210_454_255_3 * l_ + 0.793_617_785_0 * m_ - 0.004_072_046_8 * s_,
        a: 1.977_998_495_1 * l_ - 2.428_592_205_0 * m_ + 0.450_593_709_9 * s_,
        b: 0.025_904_037_1 * l_ + 0.782_771_766_2 * m_ - 0.808_675_766_0 * s_,
    }
}

fn oklab_to_linear(lab: Oklab) -> (f64, f64, f64) {
    let l_ = lab.l + 0.396_337_777_4 * lab.a + 0.215_803_757_3 * lab.b;
    let m_ = lab.l - 0.105_561_345_8 * lab.a - 0.063_854_172_8 * lab.b;
    let s_ = lab.l - 0.089_484_177_5 * lab.a - 1.291_485_548_0 * lab.b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    (
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    )
}

fn oklab_to_lch(lab: Oklab) -> (f64, f64, f64) {
    let c = (lab.a * lab.a + lab.b * lab.b).sqrt();
    let mut h = lab.b.atan2(lab.a).to_degrees();
    if h < 0.0 {
        h += 360.0;
    }
    (lab.l, c, h)
}

fn oklch_to_oklab(l: f64, c: f64, h_deg: f64) -> Oklab {
    let h = h_deg.to_radians();
    Oklab {
        l,
        a: c * h.cos(),
        b: c * h.sin(),
    }
}

fn in_gamut(l: f64, c: f64, h_deg: f64) -> bool {
    let (r, g, b) = oklab_to_linear(oklch_to_oklab(l, c, h_deg));
    (-1e-4..=1.0 + 1e-4).contains(&r)
        && (-1e-4..=1.0 + 1e-4).contains(&g)
        && (-1e-4..=1.0 + 1e-4).contains(&b)
}

fn linear_rgb_to_hex(lab: Oklab) -> String {
    let (r, g, b) = oklab_to_linear(lab);
    let enc = |c: f64| -> u8 {
        (linear_to_srgb(c.clamp(0.0, 1.0)) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    format!("#{:02x}{:02x}{:02x}", enc(r), enc(g), enc(b))
}

fn oklch_to_hex(l: f64, c: f64, h_deg: f64) -> String {
    if in_gamut(l, c, h_deg) {
        return linear_rgb_to_hex(oklch_to_oklab(l, c, h_deg));
    }
    // 超 sRGB 色域时保亮度/色相，二分收缩彩度（避免直接截断 RGB 造成偏色）
    let mut lo = 0.0;
    let mut hi = c;
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        if in_gamut(l, mid, h_deg) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    linear_rgb_to_hex(oklch_to_oklab(l, lo, h_deg))
}

/// 按锚点色板自适应扩展为 `count` 个颜色。
///
/// - 前 `base.len()` 个槽位原样保留锚点色串（含 CSS `rgba()` 形式）；
/// - 超出部分在 OKLCH 中按黄金角展开色相，并做 OKLab 最小距离筛选，
///   避免与锚点或已生成色近似重复；
/// - 结果确定性且前缀稳定：`count` 增大不改变已有槽位。
pub fn adaptive_palette<S: AsRef<str>>(base: &[S], count: usize) -> Vec<String> {
    let mut out: Vec<String> = base
        .iter()
        .take(count)
        .map(|s| s.as_ref().to_string())
        .collect();
    if out.len() >= count {
        return out;
    }

    let mut existing: Vec<Oklab> = Vec::new();
    let mut chromatic_sum_x = 0.0;
    let mut chromatic_sum_y = 0.0;
    let mut chromatic_weight = 0.0;
    let mut lum_sum = 0.0;
    let mut chroma_sum = 0.0;
    let mut parsed_count = 0.0;
    for color in base {
        if let Some(rgba) = Rgba::parse(color.as_ref()) {
            let lab = rgb_to_oklab(rgba);
            existing.push(lab);
            let (l, c, h) = oklab_to_lch(lab);
            lum_sum += l;
            chroma_sum += c;
            parsed_count += 1.0;
            if c > 0.015 {
                chromatic_sum_x += c * h.to_radians().cos();
                chromatic_sum_y += c * h.to_radians().sin();
                chromatic_weight += c;
            }
        }
    }
    let (seed_hue, avg_l, avg_c) = if parsed_count > 0.0 {
        let avg_l = (lum_sum / parsed_count).clamp(0.42, 0.74);
        let avg_c = (chroma_sum / parsed_count).clamp(0.08, 0.17);
        let hue = if chromatic_weight > 1e-4 {
            chromatic_sum_y
                .atan2(chromatic_sum_x)
                .to_degrees()
                .rem_euclid(360.0)
        } else {
            // 纯灰阶锚点（Mono）: 生成色偏蓝起步，保持与墨阶的区分度
            245.0
        };
        (hue, avg_l, avg_c)
    } else {
        (245.0, 0.62, 0.13)
    };

    let mut cursor: u64 = 0;
    while out.len() < count {
        let target_distance = match existing.len() {
            0..=15 => 0.10,
            16..=27 => 0.065,
            28..=47 => 0.045,
            _ => 0.03,
        };
        let mut best: Option<(f64, f64, f64, f64)> = None;
        for _ in 0..96 {
            let k = cursor as f64;
            cursor += 1;
            // 黄金角保证相邻生成项在色相环上尽量远离
            let hue = (seed_hue + 137.507_764_05 * (k + 1.0)).rem_euclid(360.0);
            // 明度/彩度准随机微调，扩到大数量时提供额外维度区分
            let phase_l = ((k + 1.0) * 0.618_033_988_7).fract();
            let phase_c = ((k + 1.0) * 1.618_033_988_7).fract();
            let l = (avg_l + 0.10 * (phase_l - 0.5) * 2.0).clamp(0.44, 0.76);
            let c = (avg_c * (0.82 + 0.36 * phase_c)).clamp(0.085, 0.185);
            let lab = oklch_to_oklab(l, c, hue);
            let min_dist = existing
                .iter()
                .map(|e| e.distance(lab))
                .fold(f64::INFINITY, f64::min);
            if best.map_or(true, |(d, _, _, _)| min_dist > d) {
                best = Some((min_dist, l, c, hue));
            }
            if min_dist >= target_distance {
                break;
            }
        }
        let (_, l, c, hue) = best.expect("candidate batch is non-empty");
        let hex = oklch_to_hex(l, c, hue);
        out.push(hex);
        existing.push(oklch_to_oklab(l, c, hue));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_count(colors: &[String]) -> usize {
        let mut uniq: Vec<&str> = colors.iter().map(String::as_str).collect();
        uniq.sort_unstable();
        uniq.dedup();
        uniq.len()
    }

    #[test]
    fn declared_prefix_is_preserved_and_extension_does_not_collide() {
        let base = ["#1C1C1A", "#4A4944", "#8F8E88"];
        let four = adaptive_palette(&base, 4);
        assert_eq!(four[..3], base);
        assert_ne!(four[3], base[0], "第四项不能回绕成第一项");
        assert_ne!(four[3], base[1]);
        assert_ne!(four[3], base[2]);
        let five = adaptive_palette(&base, 5);
        assert_eq!(five[..4], four[..], "增加项不改变既有槽位");
        assert_eq!(unique_count(&five), 5);
    }

    #[test]
    fn extension_is_deterministic_and_distinct_for_many_slots() {
        let base = ["#F5572F", "#22211F", "#8F8E86", "#C0BFB7"];
        let a = adaptive_palette(&base, 24);
        let b = adaptive_palette(&base, 24);
        assert_eq!(a, b);
        assert_eq!(a[..4], base);
        assert_eq!(unique_count(&a), 24, "24 项应全部互异: {a:?}");
        for c in &a[4..] {
            let parsed = Rgba::parse(c).expect("valid color");
            assert_eq!(parsed.a, 1.0);
        }
    }

    #[test]
    fn achromatic_anchor_still_generates_distinct_tail() {
        let base = ["#1C1C1A", "#4A4944", "#8F8E88", "#B0AFA9", "#D8D7D1"];
        let out = adaptive_palette(&base, 10);
        assert_eq!(out[..5], base);
        assert_eq!(unique_count(&out), 10);
    }

    #[test]
    fn count_within_base_truncates_without_rewriting() {
        let base = ["#111111", "#222222", "#333333", "#444444"];
        assert_eq!(adaptive_palette(&base, 2), vec!["#111111", "#222222"]);
        assert_eq!(adaptive_palette(&base, 0), Vec::<String>::new());
    }
}
