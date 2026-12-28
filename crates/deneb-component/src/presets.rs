//! 预设名表（v6）— lieflat 代表家族的首批 preset 名称。
//!
//! 样式默认值应用在 WIT/宿主层（`deneb-wit::session::apply_preset`），本模块是
//! 单一名称源，供 schema/describe/tests 对齐。

/// 首批 preset 名（闭集）
pub const PRESET_NAMES: &[&str] = &[
    "rung-bars",
    "tick-rows",
    "dot-cascade",
    "tick-donut",
    "hundred-field",
    "tick-gauge",
    "dumbbell",
    "matrix-heat",
    "dot-heat",
    "stream-ribbon",
    "jitter-strip",
    "waffle",
    "rung-waterfall",
    "diverging-bar",
];

/// preset 是否存在
pub fn is_preset(name: &str) -> bool {
    PRESET_NAMES.contains(&name)
}

/// 名称规范化（大小写/驼峰不敏感）
pub fn canonical_preset(name: &str) -> Option<&'static str> {
    let lower = name.trim().to_ascii_lowercase();
    PRESET_NAMES.iter().copied().find(|p| {
        p.eq_ignore_ascii_case(&lower) || p.replace('-', "") == lower.replace(['-', '_'], "")
    })
}
