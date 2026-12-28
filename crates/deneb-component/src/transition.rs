//! 过渡 / morph 引擎（v6）
//!
//! 旧/新 `ChartOutput` 在宿主驱动相位 `t ∈ [0,1]` 下融合：按 datum key 配对
//! 数据层指令，做几何/颜色/透明度插值；静态层交叉淡入淡出；不匹配项 enter/exit。
//! 纯函数、确定性（相同输入 + t 产出相同输出）。

use crate::spec::{ChartSpec, MatchKind};
use crate::ChartOutput;
use deneb_core::{
    DataTable, DrawCmd, FieldValue, FillStyle, Gradient, GradientStop, HitRegion, LayerKind,
    PathSegment, RenderLayers, RenderOutput, Rgba, StrokeStyle, TextStyle,
};

/// 过渡缓动（字符串子集；非法回落 cubic-in-out）
pub fn ease(t: f64, easing: Option<&str>) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match easing
        .unwrap_or("cubic-in-out")
        .to_ascii_lowercase()
        .as_str()
    {
        "linear" => t,
        "cubic-in" => t * t * t,
        "cubic-out" => 1.0 - (1.0 - t).powi(3),
        "quartic-out" | "quarticout" => 1.0 - (1.0 - t).powi(4),
        "quartic-in-out" => {
            if t < 0.5 {
                8.0 * t.powi(4)
            } else {
                1.0 - (-2.0 * t + 2.0).powi(4) / 2.0
            }
        }
        _ => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
            }
        }
    }
}

/// 融合旧/新输出。`stagger` 为归一化级联比例（0..0.5）。
pub fn blend_outputs(
    spec: &ChartSpec,
    old_data: &DataTable,
    old: &ChartOutput,
    new_data: &DataTable,
    new: &ChartOutput,
    t: f64,
    stagger: f64,
) -> ChartOutput {
    let t = t.clamp(0.0, 1.0);
    let easing = spec.transition.as_ref().and_then(|tr| tr.easing.as_deref());
    let eased = ease(t, easing);
    if t <= 0.0 {
        return old.clone();
    }
    if t >= 1.0 {
        return new.clone();
    }
    let key_field = spec.key_field.as_deref();
    let match_kind = spec
        .transition
        .as_ref()
        .map(|tr| tr.match_kind)
        .unwrap_or(MatchKind::Key);
    let old_keys = region_keys(&old.hit_regions, key_field, old_data);
    let new_keys = region_keys(&new.hit_regions, key_field, new_data);
    let old_map = key_to_index(&old_keys, match_kind);
    let new_map = key_to_index(&new_keys, match_kind);

    let mut layers = RenderLayers::new();
    for kind in LayerKind::all_standard_kinds() {
        let old_cmds = old
            .layers
            .get_layer(kind)
            .map(|l| l.commands.semantic.clone())
            .unwrap_or_default();
        let new_cmds = new
            .layers
            .get_layer(kind)
            .map(|l| l.commands.semantic.clone())
            .unwrap_or_default();
        let cmds = if kind == LayerKind::Data {
            blend_data_layer(
                &old_cmds, old_data, &new_cmds, new_data, &old_keys, &new_keys, &old_map, &new_map,
                eased, stagger, match_kind,
            )
        } else {
            crossfade_commands(&old_cmds, &new_cmds, eased)
        };
        layers.update_layer(kind, RenderOutput::from_commands(cmds));
    }
    ChartOutput {
        layers,
        hit_regions: new.hit_regions.clone(),
    }
}

/// 计算 hit-region 的稳定 key（显式 key_field 优先；否则全部 datum 值拼接）
fn region_key(region: &HitRegion, key_field: Option<&str>, data: &DataTable) -> String {
    if let Some(kf) = key_field {
        if let Some(idx) = data.columns.iter().position(|c| c.name == kf) {
            if let Some(v) = region.data.get(idx) {
                return format!("k:{}", field_to_key(v));
            }
        }
    }
    let joined: Vec<String> = region.data.iter().map(field_to_key).collect();
    format!("d:{}", joined.join("\u{1f}"))
}

fn region_keys(
    regions: &[HitRegion],
    key_field: Option<&str>,
    data: &DataTable,
) -> Vec<(u32, String)> {
    regions
        .iter()
        .map(|r| (r.index as u32, region_key(r, key_field, data)))
        .collect()
}

fn key_to_index(
    keys: &[(u32, String)],
    match_kind: MatchKind,
) -> std::collections::HashMap<String, usize> {
    let mut map = std::collections::HashMap::new();
    for (pos, (idx, key)) in keys.iter().enumerate() {
        match match_kind {
            MatchKind::Key => {
                map.entry(key.clone()).or_insert(*idx as usize);
            }
            MatchKind::Index => {
                map.entry(format!("i:{pos}")).or_insert(*idx as usize);
            }
        }
    }
    map
}

fn field_to_key(v: &FieldValue) -> String {
    match v {
        FieldValue::Numeric(n) => format!("n:{n:.6}"),
        FieldValue::Text(s) => format!("s:{s}"),
        FieldValue::Timestamp(t) => format!("t:{t:.6}"),
        FieldValue::Bool(b) => format!("b:{b}"),
        FieldValue::Null => "null".to_string(),
    }
}

/// 数据层融合：id 指令按 datum key 配对，非 id 指令按顺序配对；未匹配 fading。
#[allow(clippy::too_many_arguments)]
fn blend_data_layer(
    old_cmds: &[DrawCmd],
    old_data: &DataTable,
    new_cmds: &[DrawCmd],
    new_data: &DataTable,
    old_keys: &[(u32, String)],
    new_keys: &[(u32, String)],
    _old_map: &std::collections::HashMap<String, usize>,
    _new_map: &std::collections::HashMap<String, usize>,
    eased: f64,
    stagger: f64,
    match_kind: MatchKind,
) -> Vec<DrawCmd> {
    let old_id_key = command_id_keys(old_cmds, old_keys, old_data);
    let new_id_key = command_id_keys(new_cmds, new_keys, new_data);
    let old_by_id: std::collections::HashMap<u32, Vec<usize>> = group_cmd_by_id(old_cmds);
    let new_by_id: std::collections::HashMap<u32, Vec<usize>> = group_cmd_by_id(new_cmds);

    // new id -> old id
    let mut id_map: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    match match_kind {
        MatchKind::Key => {
            let old_by_key: std::collections::HashMap<&str, u32> = old_id_key
                .iter()
                .map(|(&id, key)| (key.as_str(), id))
                .collect();
            for (&new_id, key) in &new_id_key {
                if let Some(&old_id) = old_by_key.get(key.as_str()) {
                    id_map.insert(new_id, old_id);
                }
            }
        }
        MatchKind::Index => {
            let mut old_ids: Vec<u32> = old_by_id.keys().copied().collect();
            let mut new_ids: Vec<u32> = new_by_id.keys().copied().collect();
            old_ids.sort_unstable();
            new_ids.sort_unstable();
            for (n, o) in new_ids.iter().zip(old_ids.iter()) {
                id_map.insert(*n, *o);
            }
        }
    }
    let total_items = new_keys.len().max(old_keys.len()).max(1);
    let mut out: Vec<DrawCmd> = Vec::new();
    let mut old_used: std::collections::HashSet<usize> = std::collections::HashSet::new();

    // 1) 新指令（按新顺序）
    for (ci, new_cmd) in new_cmds.iter().enumerate() {
        let nid = cmd_id(new_cmd);
        if let Some(nid) = nid {
            let old_id = id_map.get(&nid).copied();
            let Some(oid) = old_id else {
                let p = local_t(eased, nid as usize, total_items, stagger);
                if p > 0.001 {
                    out.push(fade_cmd(new_cmd, p));
                }
                continue;
            };
            let new_ord = new_by_id
                .get(&nid)
                .and_then(|v| v.iter().position(|&i| i == ci))
                .unwrap_or(0);
            if let Some(&oi) = old_by_id.get(&oid).and_then(|v| v.get(new_ord)) {
                if old_used.insert(oi) {
                    let p = local_t(eased, nid as usize, total_items, stagger);
                    out.push(morph_cmd(&old_cmds[oi], new_cmd, p));
                } else {
                    out.push(fade_cmd(new_cmd, eased));
                }
            } else {
                let p = local_t(eased, nid as usize, total_items, stagger);
                if p > 0.001 {
                    out.push(fade_cmd(new_cmd, p));
                }
            }
        } else {
            // 非 id 指令：按出现顺序配对
            let ord_new = new_cmds[..ci]
                .iter()
                .filter(|c| cmd_id(c).is_none())
                .count();
            let old_noid: Vec<usize> = old_cmds
                .iter()
                .enumerate()
                .filter(|(_, c)| cmd_id(c).is_none())
                .map(|(i, _)| i)
                .collect();
            if let Some(&oi) = old_noid.get(ord_new) {
                if old_used.insert(oi) {
                    out.push(morph_cmd(&old_cmds[oi], new_cmd, eased));
                } else {
                    out.push(fade_cmd(new_cmd, eased));
                }
            } else if eased > 0.001 {
                out.push(fade_cmd(new_cmd, eased));
            }
        }
    }
    // 2) 旧指令中未匹配者退场
    for (oi, old_cmd) in old_cmds.iter().enumerate() {
        if old_used.contains(&oi) {
            continue;
        }
        let p = (1.0 - eased).clamp(0.0, 1.0);
        if p > 0.001 {
            out.push(fade_cmd(old_cmd, p));
        }
    }
    out
}

/// 把数据层指令 id 映射到 datum key。
///
/// 不同图型命令 id 语义不同：bar/scatter/pie 用行号（=`hit-region.index`），
/// line/area 的顶点圆用全局 hit-region 位次（`base + i`）。优先按
/// `hit-region.index` 映射，若命令 id 超出 hit 索引覆盖范围则回落到位次序。
fn command_id_keys(
    cmds: &[DrawCmd],
    regions: &[(u32, String)],
    _data: &DataTable,
) -> std::collections::HashMap<u32, String> {
    let ids: Vec<u32> = group_cmd_by_id(cmds).keys().copied().collect();
    let by_index: std::collections::HashMap<u32, String> = regions
        .iter()
        .map(|(idx, key)| (*idx, key.clone()))
        .collect();
    let use_index = !ids.is_empty() && ids.iter().all(|id| by_index.contains_key(id));
    let mut out = std::collections::HashMap::new();
    if use_index {
        for id in ids {
            if let Some(key) = by_index.get(&id) {
                out.insert(id, key.clone());
            }
        }
    } else {
        for (pos, (_, key)) in regions.iter().enumerate() {
            out.insert(pos as u32, key.clone());
        }
    }
    out
}

fn local_t(eased: f64, idx: usize, total: usize, stagger: f64) -> f64 {
    if stagger <= 0.0 || total <= 1 {
        return eased;
    }
    let delay = (stagger * idx as f64 / total as f64).clamp(0.0, 0.6);
    ((eased - delay) / (1.0 - delay).max(1e-6)).clamp(0.0, 1.0)
}

fn group_cmd_by_id(cmds: &[DrawCmd]) -> std::collections::HashMap<u32, Vec<usize>> {
    let mut map: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
    for (i, c) in cmds.iter().enumerate() {
        if let Some(id) = cmd_id(c) {
            map.entry(id).or_default().push(i);
        }
    }
    map
}

fn cmd_id(cmd: &DrawCmd) -> Option<u32> {
    match cmd {
        DrawCmd::Rect { id, .. }
        | DrawCmd::Path { id, .. }
        | DrawCmd::Circle { id, .. }
        | DrawCmd::Arc { id, .. } => *id,
        _ => None,
    }
}

/// 静态层交叉淡入淡出：旧/新指令按 alpha 叠放（t=0/1 已在入口短路）
fn crossfade_commands(old: &[DrawCmd], new: &[DrawCmd], t: f64) -> Vec<DrawCmd> {
    let mut out = Vec::new();
    if t < 0.999 {
        for c in old {
            out.push(fade_cmd(c, 1.0 - t));
        }
    }
    if t > 0.001 {
        for c in new {
            out.push(fade_cmd(c, t));
        }
    }
    out
}

/// 透明度缩放（递归 Group）
pub fn fade_cmd(cmd: &DrawCmd, alpha: f64) -> DrawCmd {
    let alpha = alpha.clamp(0.0, 1.0);
    match cmd {
        DrawCmd::Rect {
            x,
            y,
            width,
            height,
            fill,
            stroke,
            corner_radius,
            corner_radii,
            id,
        } => DrawCmd::Rect {
            x: *x,
            y: *y,
            width: *width,
            height: *height,
            fill: fill.as_ref().map(|f| fade_fill(f, alpha)),
            stroke: stroke.as_ref().map(|s| fade_stroke(s, alpha)),
            corner_radius: *corner_radius,
            corner_radii: *corner_radii,
            id: *id,
        },
        DrawCmd::Path {
            segments,
            fill,
            stroke,
            dash,
            line_cap,
            id,
        } => DrawCmd::Path {
            segments: segments.clone(),
            fill: fill.as_ref().map(|f| fade_fill(f, alpha)),
            stroke: stroke.as_ref().map(|s| fade_stroke(s, alpha)),
            dash: dash.clone(),
            line_cap: line_cap.clone(),
            id: *id,
        },
        DrawCmd::Circle {
            cx,
            cy,
            r,
            fill,
            stroke,
            id,
        } => DrawCmd::Circle {
            cx: *cx,
            cy: *cy,
            r: *r,
            fill: fill.as_ref().map(|f| fade_fill(f, alpha)),
            stroke: stroke.as_ref().map(|s| fade_stroke(s, alpha)),
            id: *id,
        },
        DrawCmd::Arc {
            cx,
            cy,
            r,
            start_angle,
            end_angle,
            fill,
            stroke,
            id,
        } => DrawCmd::Arc {
            cx: *cx,
            cy: *cy,
            r: *r,
            start_angle: *start_angle,
            end_angle: *end_angle,
            fill: fill.as_ref().map(|f| fade_fill(f, alpha)),
            stroke: stroke.as_ref().map(|s| fade_stroke(s, alpha)),
            id: *id,
        },
        DrawCmd::Text {
            x,
            y,
            content,
            style,
            anchor,
            baseline,
        } => {
            let mut st = style.clone();
            st.fill = fade_fill(&style.fill, alpha);
            DrawCmd::Text {
                x: *x,
                y: *y,
                content: content.clone(),
                style: st,
                anchor: *anchor,
                baseline: *baseline,
            }
        }
        DrawCmd::Group { label, items } => DrawCmd::Group {
            label: label.clone(),
            items: items.iter().map(|c| fade_cmd(c, alpha)).collect(),
        },
    }
}

fn fade_fill(fill: &FillStyle, alpha: f64) -> FillStyle {
    match fill {
        FillStyle::Color(c) => FillStyle::Color(scale_alpha(c, alpha)),
        FillStyle::Gradient(g) => FillStyle::Gradient(Gradient {
            kind: g.kind.clone(),
            stops: g
                .stops
                .iter()
                .map(|s| GradientStop {
                    offset: s.offset,
                    color: scale_alpha(&s.color, alpha),
                })
                .collect(),
        }),
        FillStyle::None => FillStyle::None,
    }
}

fn fade_stroke(stroke: &StrokeStyle, alpha: f64) -> StrokeStyle {
    match stroke {
        StrokeStyle::Color(c) => StrokeStyle::Color(scale_alpha(c, alpha)),
        StrokeStyle::WithWidth { color, width } => StrokeStyle::WithWidth {
            color: scale_alpha(color, alpha),
            width: *width,
        },
        StrokeStyle::None => StrokeStyle::None,
    }
}

fn scale_alpha(color: &str, alpha: f64) -> String {
    match Rgba::parse(color) {
        Some(c) => Rgba {
            a: (c.a * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0),
            ..c
        }
        .to_css(),
        None => color.to_string(),
    }
}

fn lerp_color(a: &str, b: &str, t: f64) -> String {
    match (Rgba::parse(a), Rgba::parse(b)) {
        (Some(ca), Some(cb)) => {
            let mix = |x: u8, y: u8| -> u8 {
                (x as f64 + (y as f64 - x as f64) * t)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            Rgba {
                r: mix(ca.r, cb.r),
                g: mix(ca.g, cb.g),
                b: mix(ca.b, cb.b),
                a: ca.a + (cb.a - ca.a) * t,
            }
            .to_css()
        }
        _ => {
            if t < 0.5 {
                a.to_string()
            } else {
                b.to_string()
            }
        }
    }
}

fn lerp_fill(a: Option<&FillStyle>, b: Option<&FillStyle>, t: f64) -> Option<FillStyle> {
    match (a, b) {
        (Some(FillStyle::Color(ca)), Some(FillStyle::Color(cb))) => {
            Some(FillStyle::Color(lerp_color(ca, cb, t)))
        }
        (Some(FillStyle::Gradient(ga)), Some(FillStyle::Gradient(gb))) => {
            let stops = if ga.stops.len() == gb.stops.len() {
                ga.stops
                    .iter()
                    .zip(&gb.stops)
                    .map(|(sa, sb)| GradientStop {
                        offset: sa.offset + (sb.offset - sa.offset) * t,
                        color: lerp_color(&sa.color, &sb.color, t),
                    })
                    .collect()
            } else if t < 0.5 {
                ga.stops.clone()
            } else {
                gb.stops.clone()
            };
            Some(FillStyle::Gradient(Gradient {
                kind: if t < 0.5 {
                    ga.kind.clone()
                } else {
                    gb.kind.clone()
                },
                stops,
            }))
        }
        (Some(fa), Some(fb)) => {
            if t < 0.5 {
                Some(fa.clone())
            } else {
                Some(fb.clone())
            }
        }
        (Some(f), None) => Some(fade_fill(f, 1.0 - t)),
        (None, Some(f)) => Some(fade_fill(f, t)),
        (None, None) => None,
    }
}

fn lerp_stroke(a: Option<&StrokeStyle>, b: Option<&StrokeStyle>, t: f64) -> Option<StrokeStyle> {
    match (a, b) {
        (Some(StrokeStyle::Color(ca)), Some(StrokeStyle::Color(cb))) => {
            Some(StrokeStyle::Color(lerp_color(ca, cb, t)))
        }
        (
            Some(StrokeStyle::WithWidth {
                color: ca,
                width: wa,
            }),
            Some(StrokeStyle::WithWidth {
                color: cb,
                width: wb,
            }),
        ) => Some(StrokeStyle::WithWidth {
            color: lerp_color(ca, cb, t),
            width: wa + (wb - wa) * t,
        }),
        (Some(sa), Some(sb)) => {
            if t < 0.5 {
                Some(sa.clone())
            } else {
                Some(sb.clone())
            }
        }
        (Some(s), None) => Some(fade_stroke(s, 1.0 - t)),
        (None, Some(s)) => Some(fade_stroke(s, t)),
        (None, None) => None,
    }
}

/// 形状轮廓采样（用于跨形状 morph）
fn outline(cmd: &DrawCmd) -> Option<Vec<(f64, f64)>> {
    const N: usize = 24;
    match cmd {
        DrawCmd::Rect {
            x,
            y,
            width,
            height,
            ..
        } => {
            let r = width.min(*height) * 0.18;
            let mut pts = Vec::with_capacity(N);
            for i in 0..N {
                let a = i as f64 / N as f64 * std::f64::consts::TAU;
                // 超椭圆近似圆角矩形
                let c = a.cos();
                let s = a.sin();
                let cx = x + width / 2.0;
                let cy = y + height / 2.0;
                let hx = (width / 2.0 - r).max(0.0);
                let hy = (height / 2.0 - r).max(0.0);
                let px = cx + hx * c.signum() + r * c;
                let py = cy + hy * s.signum() + r * s;
                pts.push((px, py));
            }
            Some(pts)
        }
        DrawCmd::Circle { cx, cy, r, .. } => Some(
            (0..N)
                .map(|i| {
                    let a = i as f64 / N as f64 * std::f64::consts::TAU;
                    (cx + r * a.cos(), cy + r * a.sin())
                })
                .collect(),
        ),
        DrawCmd::Arc {
            cx,
            cy,
            r,
            start_angle,
            end_angle,
            ..
        } => {
            let mut pts = Vec::with_capacity(N);
            pts.push((*cx, *cy));
            let steps = N - 1;
            for i in 0..=steps {
                let a = start_angle + (end_angle - start_angle) * i as f64 / steps as f64;
                pts.push((cx + r * a.cos(), cy + r * a.sin()));
            }
            Some(pts)
        }
        DrawCmd::Path { segments, .. } => {
            let mut pts = Vec::new();
            for seg in segments {
                match seg {
                    PathSegment::MoveTo(x, y) | PathSegment::LineTo(x, y) => pts.push((*x, *y)),
                    PathSegment::BezierTo(_, _, _, _, x, y)
                    | PathSegment::QuadraticTo(_, _, x, y) => pts.push((*x, *y)),
                    PathSegment::Arc(_, _, _, _, _, _) | PathSegment::Close => {}
                }
            }
            if pts.len() >= 3 {
                Some(pts)
            } else {
                None
            }
        }
        DrawCmd::Text { .. } | DrawCmd::Group { .. } => None,
    }
}

fn polygon_path(
    pts: &[(f64, f64)],
    fill: Option<FillStyle>,
    stroke: Option<StrokeStyle>,
    id: Option<u32>,
) -> DrawCmd {
    let mut segs = Vec::with_capacity(pts.len() + 2);
    if let Some((x, y)) = pts.first() {
        segs.push(PathSegment::MoveTo(*x, *y));
    }
    for (x, y) in pts.iter().skip(1) {
        segs.push(PathSegment::LineTo(*x, *y));
    }
    segs.push(PathSegment::Close);
    DrawCmd::Path {
        segments: segs,
        fill,
        stroke,
        dash: None,
        line_cap: None,
        id,
    }
}

fn morph_cmd(old: &DrawCmd, new: &DrawCmd, t: f64) -> DrawCmd {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return old.clone();
    }
    if t >= 1.0 {
        return new.clone();
    }
    // Path → Path：同构段落逐点/控制点插值；段落不同构时按折线重采样,t 中
    // 连续过渡（line/area 数据更新与 line↔area 同数据切换走此臂）。
    if let (
        DrawCmd::Path {
            segments: sa,
            fill: fa,
            stroke: sta,
            dash: da,
            line_cap: la,
            id: _,
        },
        DrawCmd::Path {
            segments: sb,
            fill: fb,
            stroke: stb,
            dash: db,
            line_cap: lb,
            id: id2,
        },
    ) = (old, new)
    {
        return morph_path(
            sa,
            fa.as_ref(),
            sta.as_ref(),
            da.as_ref().map(|v| v.as_slice()),
            la.as_ref(),
            sb,
            fb.as_ref(),
            stb.as_ref(),
            db.as_ref().map(|v| v.as_slice()),
            lb.as_ref(),
            t,
            *id2,
        );
    }
    // 同类型直接参数插值
    match (old, new) {
        (
            DrawCmd::Rect {
                x: x1,
                y: y1,
                width: w1,
                height: h1,
                fill: f1,
                stroke: s1,
                corner_radius: cr1,
                corner_radii: crr1,
                id: _,
            },
            DrawCmd::Rect {
                x: x2,
                y: y2,
                width: w2,
                height: h2,
                fill: f2,
                stroke: s2,
                corner_radius: cr2,
                corner_radii: crr2,
                id: id2,
            },
        ) => DrawCmd::Rect {
            x: x1 + (x2 - x1) * t,
            y: y1 + (y2 - y1) * t,
            width: w1 + (w2 - w1) * t,
            height: h1 + (h2 - h1) * t,
            fill: lerp_fill(f1.as_ref(), f2.as_ref(), t),
            stroke: lerp_stroke(s1.as_ref(), s2.as_ref(), t),
            corner_radius: match (cr1, cr2) {
                (Some(a), Some(b)) => Some(a + (b - a) * t),
                (Some(a), None) => Some(*a),
                (None, Some(b)) => Some(*b),
                _ => None,
            },
            corner_radii: match (crr1, crr2) {
                (Some(a), Some(b)) => Some((
                    a.0 + (b.0 - a.0) * t,
                    a.1 + (b.1 - a.1) * t,
                    a.2 + (b.2 - a.2) * t,
                    a.3 + (b.3 - a.3) * t,
                )),
                (Some(a), None) => Some(*a),
                (None, Some(b)) => Some(*b),
                _ => None,
            },
            id: *id2,
        },
        (
            DrawCmd::Circle {
                cx: x1,
                cy: y1,
                r: r1,
                fill: f1,
                stroke: s1,
                id: _,
            },
            DrawCmd::Circle {
                cx: x2,
                cy: y2,
                r: r2,
                fill: f2,
                stroke: s2,
                id: id2,
            },
        ) => DrawCmd::Circle {
            cx: x1 + (x2 - x1) * t,
            cy: y1 + (y2 - y1) * t,
            r: r1 + (r2 - r1) * t,
            fill: lerp_fill(f1.as_ref(), f2.as_ref(), t),
            stroke: lerp_stroke(s1.as_ref(), s2.as_ref(), t),
            id: *id2,
        },
        (
            DrawCmd::Arc {
                cx: x1,
                cy: y1,
                r: r1,
                start_angle: a1,
                end_angle: b1,
                fill: f1,
                stroke: s1,
                id: _,
            },
            DrawCmd::Arc {
                cx: x2,
                cy: y2,
                r: r2,
                start_angle: a2,
                end_angle: b2,
                fill: f2,
                stroke: s2,
                id: id2,
            },
        ) => DrawCmd::Arc {
            cx: x1 + (x2 - x1) * t,
            cy: y1 + (y2 - y1) * t,
            r: r1 + (r2 - r1) * t,
            start_angle: a1 + (a2 - a1) * t,
            end_angle: b1 + (b2 - b1) * t,
            fill: lerp_fill(f1.as_ref(), f2.as_ref(), t),
            stroke: lerp_stroke(s1.as_ref(), s2.as_ref(), t),
            id: *id2,
        },
        _ => {
            // 跨形状/路径：轮廓采样插值
            if let (Some(oa), Some(ob)) = (outline(old), outline(new)) {
                let n = oa.len().max(ob.len()).max(3);
                let resample = |pts: &[(f64, f64)]| -> Vec<(f64, f64)> {
                    if pts.len() == n {
                        return pts.to_vec();
                    }
                    let mut out = Vec::with_capacity(n);
                    for i in 0..n {
                        let f = i as f64 / (n - 1) as f64 * (pts.len() - 1) as f64;
                        let i0 = f.floor() as usize;
                        let i1 = (i0 + 1).min(pts.len() - 1);
                        let fr = f - i0 as f64;
                        let (x0, y0) = pts[i0];
                        let (x1, y1) = pts[i1];
                        out.push((x0 + (x1 - x0) * fr, y0 + (y1 - y0) * fr));
                    }
                    out
                };
                let pa = resample(&oa);
                let pb = resample(&ob);
                let pts: Vec<(f64, f64)> = pa
                    .iter()
                    .zip(&pb)
                    .map(|((x1, y1), (x2, y2))| (x1 + (x2 - x1) * t, y1 + (y2 - y1) * t))
                    .collect();
                let fill = lerp_fill(cmd_fill(old), cmd_fill(new), t);
                let stroke = lerp_stroke(cmd_stroke(old), cmd_stroke(new), t);
                return polygon_path(&pts, fill, stroke, cmd_id(new));
            }
            if let (
                DrawCmd::Text {
                    x: x1,
                    y: y1,
                    style: s1,
                    ..
                },
                DrawCmd::Text {
                    x: x2,
                    y: y2,
                    style: s2,
                    anchor,
                    baseline,
                    ..
                },
            ) = (old, new)
            {
                let mut st: TextStyle = if t < 0.5 { s1.clone() } else { s2.clone() };
                st.fill = lerp_fill(Some(&s1.fill), Some(&s2.fill), t).unwrap_or(FillStyle::None);
                return DrawCmd::Text {
                    x: x1 + (x2 - x1) * t,
                    y: y1 + (y2 - y1) * t,
                    content: if t < 0.5 {
                        match old {
                            DrawCmd::Text { content, .. } => content.clone(),
                            _ => String::new(),
                        }
                    } else {
                        match new {
                            DrawCmd::Text { content, .. } => content.clone(),
                            _ => String::new(),
                        }
                    },
                    style: st,
                    anchor: *anchor,
                    baseline: *baseline,
                };
            }
            // 无法配对：新指令按 t 淡入、旧指令按 1-t 淡出（取主导侧）
            if t < 0.5 {
                fade_cmd(old, (1.0 - t * 2.0).max(0.0))
            } else {
                fade_cmd(new, ((t - 0.5) * 2.0).max(0.0))
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn morph_path(
    sa: &[PathSegment],
    fa: Option<&FillStyle>,
    sta: Option<&StrokeStyle>,
    da: Option<&[f64]>,
    la: Option<&String>,
    sb: &[PathSegment],
    fb: Option<&FillStyle>,
    stb: Option<&StrokeStyle>,
    db: Option<&[f64]>,
    lb: Option<&String>,
    t: f64,
    id: Option<u32>,
) -> DrawCmd {
    let fill = lerp_fill(fa, fb, t);
    let stroke = lerp_stroke(sta, stb, t);
    let dash = if t < 0.5 {
        da.map(|v| v.to_vec())
    } else {
        db.map(|v| v.to_vec())
    };
    let line_cap = if t < 0.5 { la.cloned() } else { lb.cloned() };
    let segments = if let Some(segs) = interpolate_segments(sa, sb, t) {
        segs
    } else {
        let pa = sample_segments(sa);
        let pb = sample_segments(sb);
        if pa.len() < 2 || pb.len() < 2 {
            if t < 0.5 {
                return fade_cmd(
                    &DrawCmd::Path {
                        segments: sa.to_vec(),
                        fill: fa.cloned(),
                        stroke: sta.cloned(),
                        dash: da.map(|v| v.to_vec()),
                        line_cap: la.cloned(),
                        id,
                    },
                    1.0 - t * 2.0,
                );
            }
            return fade_cmd(
                &DrawCmd::Path {
                    segments: sb.to_vec(),
                    fill: fb.cloned(),
                    stroke: stb.cloned(),
                    dash: db.map(|v| v.to_vec()),
                    line_cap: lb.cloned(),
                    id,
                },
                (t - 0.5) * 2.0,
            );
        }
        let n = 48usize;
        let ra = resample(&pa, n);
        let rb = resample(&pb, n);
        let mut segs = Vec::with_capacity(n + 2);
        let pts: Vec<(f64, f64)> = ra
            .iter()
            .zip(rb.iter())
            .map(|((x1, y1), (x2, y2))| (x1 + (x2 - x1) * t, y1 + (y2 - y1) * t))
            .collect();
        segs.push(PathSegment::MoveTo(pts[0].0, pts[0].1));
        for (x, y) in pts.iter().skip(1) {
            segs.push(PathSegment::LineTo(*x, *y));
        }
        let closed = fill.is_some()
            || fa.is_some()
            || fb.is_some()
            || matches!(sa.last(), Some(PathSegment::Close))
            || matches!(sb.last(), Some(PathSegment::Close));
        if closed {
            segs.push(PathSegment::Close);
        }
        segs
    };
    DrawCmd::Path {
        segments,
        fill,
        stroke,
        dash,
        line_cap,
        id,
    }
}

fn interpolate_segments(
    sa: &[PathSegment],
    sb: &[PathSegment],
    t: f64,
) -> Option<Vec<PathSegment>> {
    if sa.len() != sb.len() {
        return None;
    }
    let lerp = |a: f64, b: f64| a + (b - a) * t;
    let mut out = Vec::with_capacity(sa.len());
    for (a, b) in sa.iter().zip(sb.iter()) {
        let seg = match (a, b) {
            (PathSegment::MoveTo(x1, y1), PathSegment::MoveTo(x2, y2)) => {
                PathSegment::MoveTo(lerp(*x1, *x2), lerp(*y1, *y2))
            }
            (PathSegment::LineTo(x1, y1), PathSegment::LineTo(x2, y2)) => {
                PathSegment::LineTo(lerp(*x1, *x2), lerp(*y1, *y2))
            }
            (
                PathSegment::BezierTo(c1x, c1y, c2x, c2y, x1, y1),
                PathSegment::BezierTo(d1x, d1y, d2x, d2y, x2, y2),
            ) => PathSegment::BezierTo(
                lerp(*c1x, *d1x),
                lerp(*c1y, *d1y),
                lerp(*c2x, *d2x),
                lerp(*c2y, *d2y),
                lerp(*x1, *x2),
                lerp(*y1, *y2),
            ),
            (
                PathSegment::QuadraticTo(cx1, cy1, x1, y1),
                PathSegment::QuadraticTo(cx2, cy2, x2, y2),
            ) => PathSegment::QuadraticTo(
                lerp(*cx1, *cx2),
                lerp(*cy1, *cy2),
                lerp(*x1, *x2),
                lerp(*y1, *y2),
            ),
            (
                PathSegment::Arc(x1, y1, r1, a0a, a1a, ac1),
                PathSegment::Arc(x2, y2, r2, a0b, a1b, ac2),
            ) => PathSegment::Arc(
                lerp(*x1, *x2),
                lerp(*y1, *y2),
                lerp(*r1, *r2),
                lerp(*a0a, *a0b),
                lerp(*a1a, *a1b),
                if t < 0.5 { *ac1 } else { *ac2 },
            ),
            (PathSegment::Close, PathSegment::Close) => PathSegment::Close,
            _ => return None,
        };
        out.push(seg);
    }
    Some(out)
}

fn sample_segments(segments: &[PathSegment]) -> Vec<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = Vec::new();
    let mut cur = (0.0, 0.0);
    let mut start = (0.0, 0.0);
    for seg in segments {
        match seg {
            PathSegment::MoveTo(x, y) => {
                cur = (*x, *y);
                start = cur;
                pts.push(cur);
            }
            PathSegment::LineTo(x, y) => {
                cur = (*x, *y);
                pts.push(cur);
            }
            PathSegment::QuadraticTo(cx, cy, x, y) => {
                for k in 1..=6 {
                    let u = k as f64 / 6.0;
                    let a = (1.0 - u) * (1.0 - u);
                    let b = 2.0 * (1.0 - u) * u;
                    let c = u * u;
                    pts.push((a * cur.0 + b * *cx + c * *x, a * cur.1 + b * *cy + c * *y));
                }
                cur = (*x, *y);
            }
            PathSegment::BezierTo(c1x, c1y, c2x, c2y, x, y) => {
                for k in 1..=8 {
                    let u = k as f64 / 8.0;
                    let a = (1.0 - u).powi(3);
                    let b = 3.0 * (1.0 - u).powi(2) * u;
                    let c = 3.0 * (1.0 - u) * u * u;
                    let d = u.powi(3);
                    pts.push((
                        a * cur.0 + b * *c1x + c * *c2x + d * *x,
                        a * cur.1 + b * *c1y + c * *c2y + d * *y,
                    ));
                }
                cur = (*x, *y);
            }
            PathSegment::Arc(cx, cy, r, a0, a1, _) => {
                for k in 1..=8 {
                    let u = k as f64 / 8.0;
                    let ang = a0 + (a1 - a0) * u;
                    pts.push((cx + r * ang.cos(), cy + r * ang.sin()));
                }
                cur = (cx + r * a1.cos(), cy + r * a1.sin());
            }
            PathSegment::Close => {
                cur = start;
                pts.push(cur);
            }
        }
    }
    pts
}

fn resample(pts: &[(f64, f64)], n: usize) -> Vec<(f64, f64)> {
    if pts.len() == n {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let f = if n <= 1 {
            0.0
        } else {
            i as f64 / (n - 1) as f64 * (pts.len() - 1) as f64
        };
        let i0 = f.floor() as usize;
        let i1 = (i0 + 1).min(pts.len() - 1);
        let fr = f - i0 as f64;
        let (x0, y0) = pts[i0];
        let (x1, y1) = pts[i1];
        out.push((x0 + (x1 - x0) * fr, y0 + (y1 - y0) * fr));
    }
    out
}

fn cmd_fill(cmd: &DrawCmd) -> Option<&FillStyle> {
    match cmd {
        DrawCmd::Rect { fill, .. }
        | DrawCmd::Path { fill, .. }
        | DrawCmd::Circle { fill, .. }
        | DrawCmd::Arc { fill, .. } => fill.as_ref(),
        _ => None,
    }
}

fn cmd_stroke(cmd: &DrawCmd) -> Option<&StrokeStyle> {
    match cmd {
        DrawCmd::Rect { stroke, .. }
        | DrawCmd::Path { stroke, .. }
        | DrawCmd::Circle { stroke, .. }
        | DrawCmd::Arc { stroke, .. } => stroke.as_ref(),
        _ => None,
    }
}
