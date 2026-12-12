//! line/area 路径插值器 — Vega-Lite interpolate 词表（v5）
//!
//! 单源承载四词的采样点 → 路径段投影：`linear`（直连，缺省）、
//! `monotone`（Fritsch-Carlson 单调三次样条）、`step`（step-after 阶梯）、
//! `basis`（均匀三次 B 样条）。line 描边与 area 上边界共用本模块——禁在
//! 渲染器内散落各自的路径生成副本。

use crate::spec::Interpolate;
use deneb_core::PathSegment;

/// 按插值词投影采样点为路径段（不含填充闭合——area 的基线边由调用方追加）。
///
/// 退化约定：<2 点 = 单 MoveTo（或空）；重复 x 的段由各插值器防御处理
/// （monotone 割线斜率零化、step 竖直段、basis 除零保护）。
pub fn interpolate_segments(points: &[(f64, f64)], method: Interpolate) -> Vec<PathSegment> {
    match method {
        Interpolate::Linear => linear_segments(points),
        Interpolate::Monotone => monotone_segments(points),
        Interpolate::Step => step_segments(points),
        Interpolate::Basis => basis_segments(points),
    }
}

/// `linear`：采样点直连（v5 前行为）。
pub fn linear_segments(points: &[(f64, f64)]) -> Vec<PathSegment> {
    let mut segments = Vec::with_capacity(points.len().max(1));
    let Some(&(first_x, first_y)) = points.first() else {
        return segments;
    };
    segments.push(PathSegment::MoveTo(first_x, first_y));
    for &(x, y) in &points[1..] {
        segments.push(PathSegment::LineTo(x, y));
    }
    segments
}

/// `step`：step-after 阶梯——水平先行至下一点的 x，竖直后至其 y。
pub fn step_segments(points: &[(f64, f64)]) -> Vec<PathSegment> {
    let mut segments = Vec::with_capacity(points.len() * 2);
    let Some(&(first_x, first_y)) = points.first() else {
        return segments;
    };
    segments.push(PathSegment::MoveTo(first_x, first_y));
    for window in points.windows(2) {
        let (_, y0) = window[0];
        let (x1, y1) = window[1];
        segments.push(PathSegment::LineTo(x1, y0));
        segments.push(PathSegment::LineTo(x1, y1));
    }
    segments
}

/// `basis`：均匀三次 B 样条（d3 curveBasis 语义——曲线不过采样点）。
///
/// 端点复制钳制（[p0, p0, …, pn, pn]），逐段 de Boor 控制点：
/// 段 (q[i-1], q[i], q[i+1], q[i+2]) 上 `c1 = (q[i]·2 + q[i+1])/3`、
/// `c2 = (q[i] + q[i+1]·2)/3`，段起止点为三次滑动平均。
pub fn basis_segments(points: &[(f64, f64)]) -> Vec<PathSegment> {
    if points.len() < 3 {
        return linear_segments(points);
    }
    let mut q: Vec<(f64, f64)> = Vec::with_capacity(points.len() + 2);
    q.push(points[0]);
    q.extend_from_slice(points);
    q.push(*points.last().unwrap());

    let mut segments = Vec::with_capacity(points.len());
    segments.push(PathSegment::MoveTo(
        (q[0].0 + 4.0 * q[1].0 + q[2].0) / 6.0,
        (q[0].1 + 4.0 * q[1].1 + q[2].1) / 6.0,
    ));
    for i in 1..q.len() - 2 {
        // 段起点 = 上一段终点(同式),故此处只需 p1/p2/p3
        let (p1, p2, p3) = (q[i], q[i + 1], q[i + 2]);
        let c1 = (p1.0 * 2.0 + p2.0) / 3.0;
        let c1y = (p1.1 * 2.0 + p2.1) / 3.0;
        let c2 = (p1.0 + p2.0 * 2.0) / 3.0;
        let c2y = (p1.1 + p2.1 * 2.0) / 3.0;
        let end = (
            (p1.0 + 4.0 * p2.0 + p3.0) / 6.0,
            (p1.1 + 4.0 * p2.1 + p3.1) / 6.0,
        );
        segments.push(PathSegment::BezierTo(c1, c1y, c2, c2y, end.0, end.1));
    }
    segments
}

/// `monotone`：Fritsch-Carlson 单调三次插值 — 切线限制保证零过冲。
///
/// 逐段斜率取相邻割线斜率均值，极值点（斜率变号）切线归零，再以
/// alpha²+beta² ≤ 9 约束收紧 — 数学保证曲线不越过数据点包络。
/// <3 点退化为直线段。
pub fn monotone_segments(points: &[(f64, f64)]) -> Vec<PathSegment> {
    let n = points.len();
    if n < 3 {
        return linear_segments(points);
    }

    // 割线斜率
    let dx: Vec<f64> = (0..n - 1).map(|i| points[i + 1].0 - points[i].0).collect();
    let slope: Vec<f64> = (0..n - 1)
        .map(|i| {
            let dy = points[i + 1].1 - points[i].1;
            if dx[i].abs() > f64::EPSILON {
                dy / dx[i]
            } else {
                0.0
            }
        })
        .collect();

    // 初始切线:端点取相邻割线,内点取均值(极值点归零)
    let mut m = vec![0.0f64; n];
    m[0] = slope[0];
    m[n - 1] = slope[n - 2];
    for i in 1..n - 1 {
        m[i] = if slope[i - 1] * slope[i] <= 0.0 {
            0.0
        } else {
            (slope[i - 1] + slope[i]) * 0.5
        };
    }

    // Fritsch-Carlson 限制:同段两切线的 alpha²+beta² ≤ 9
    for i in 0..n - 1 {
        if slope[i].abs() <= f64::EPSILON {
            m[i] = 0.0;
            m[i + 1] = 0.0;
            continue;
        }
        let alpha = m[i] / slope[i];
        let beta = m[i + 1] / slope[i];
        let norm = alpha * alpha + beta * beta;
        if norm > 9.0 {
            let tau = 3.0 / norm.sqrt();
            m[i] = tau * alpha * slope[i];
            m[i + 1] = tau * beta * slope[i];
        }
    }

    let mut segments = Vec::with_capacity(n);
    segments.push(PathSegment::MoveTo(points[0].0, points[0].1));
    for i in 0..n - 1 {
        let h = dx[i];
        segments.push(PathSegment::BezierTo(
            points[i].0 + h / 3.0,
            points[i].1 + m[i] * h / 3.0,
            points[i + 1].0 - h / 3.0,
            points[i + 1].1 - m[i + 1] * h / 3.0,
            points[i + 1].0,
            points[i + 1].1,
        ));
    }
    segments
}

/// 路径段点数摘要（测试与几何断言消费：(MoveTo, LineTo, BezierTo, 其他) 计数）。
pub fn segment_shape(segments: &[PathSegment]) -> (usize, usize, usize, usize) {
    let mut counts = (0usize, 0usize, 0usize, 0usize);
    for seg in segments {
        match seg {
            PathSegment::MoveTo(..) => counts.0 += 1,
            PathSegment::LineTo(..) => counts.1 += 1,
            PathSegment::BezierTo(..) => counts.2 += 1,
            _ => counts.3 += 1,
        }
    }
    counts
}
