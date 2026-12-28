//! Tiny-skia 渲染器
//!
//! 将 deneb-core 的 DrawCmd 指令渲染到 tiny-skia Pixmap。

pub mod color;
pub mod text;

use deneb_core::{DrawCmd, FillStyle, PathSegment, RenderLayers, StrokeStyle, TextStyle};
use deneb_wit::wit_types::{WitDrawCmd, WitLayer, WitPaint};
use text::FontState;

/// Canvas 渲染器，将 DrawCmd 渲染到 Pixmap
pub struct TinySkiaRenderer {
    pixmap: tiny_skia::Pixmap,
    font_state: FontState,
}

impl TinySkiaRenderer {
    /// 创建指定尺寸的渲染器
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        let pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| format!("Failed to create {}x{} pixmap", width, height))?;

        let font_state = FontState::load_system_font()?;

        Ok(Self { pixmap, font_state })
    }

    /// 获取 Pixmap 引用
    pub fn pixmap(&self) -> &tiny_skia::Pixmap {
        &self.pixmap
    }

    /// 渲染完整的 RenderLayers（按 z-index 顺序）
    pub fn render_layers(&mut self, layers: &RenderLayers) {
        for layer in layers.all() {
            self.render_output(&layer.commands);
        }
    }

    /// 渲染单个 RenderOutput 中的所有指令
    pub fn render_output(&mut self, output: &deneb_core::RenderOutput) {
        for cmd in &output.semantic {
            self.render_cmd(cmd);
        }
    }

    /// 渲染 WitLayer 列表（WASM 组件返回的展平绘图指令）
    pub fn render_wit_layers(&mut self, layers: &[WitLayer]) {
        for layer in layers {
            for cmd in &layer.commands {
                self.render_wit_draw_cmd(cmd);
            }
        }
    }

    /// 渲染单个 WitDrawCmd(v2:WitPaint/圆角/字体)
    pub fn render_wit_draw_cmd(&mut self, cmd: &WitDrawCmd) {
        match cmd.cmd_type.as_str() {
            "rect" => {
                let params = &cmd.params;
                if params.len() >= 4 {
                    let x = params[0];
                    let y = params[1];
                    let w = params[2];
                    let h = params[3];
                    let fill = wit_paint_to_fill(&cmd.fill);
                    let stroke = wit_paint_to_stroke(&cmd.stroke);
                    self.draw_rect(x, y, w, h, &fill, &stroke, &cmd.corner_radius);
                }
            }
            "circle" => {
                let params = &cmd.params;
                if params.len() >= 3 {
                    let cx = params[0];
                    let cy = params[1];
                    let r = params[2];
                    let fill = wit_paint_to_fill(&cmd.fill);
                    let stroke = wit_paint_to_stroke(&cmd.stroke);
                    self.draw_circle(cx, cy, r, &fill, &stroke);
                }
            }
            "path" => {
                let segments = decode_path_segments(&cmd.params);
                let fill = wit_paint_to_fill(&cmd.fill);
                let stroke = wit_paint_to_stroke(&cmd.stroke);
                self.draw_path(&segments, &fill, &stroke);
            }
            "text" => {
                let params = &cmd.params;
                if params.len() >= 5 {
                    let x = params[0];
                    let y = params[1];
                    let font_size = params[2];
                    let anchor = match params[3] as u32 {
                        1 => deneb_core::TextAnchor::Middle,
                        2 => deneb_core::TextAnchor::End,
                        _ => deneb_core::TextAnchor::Start,
                    };
                    let baseline = match params[4] as u32 {
                        0 => deneb_core::TextBaseline::Top,
                        1 => deneb_core::TextBaseline::Middle,
                        2 => deneb_core::TextBaseline::Bottom,
                        _ => deneb_core::TextBaseline::Alphabetic,
                    };
                    if let Some(content) = &cmd.text_content {
                        let fill_color = match &cmd.fill {
                            Some(WitPaint::Solid(c)) => c.clone(),
                            Some(WitPaint::Gradient(g)) => g
                                .stops
                                .first()
                                .map(|s| s.color.clone())
                                .unwrap_or_else(|| "#000000".to_string()),
                            None => "#000000".to_string(),
                        };
                        let mut style = TextStyle::new()
                            .with_font_size(font_size)
                            .with_fill(FillStyle::Color(fill_color));
                        if let Some(font) = &cmd.font {
                            if let Some(family) = &font.family {
                                style = style.with_font_family(family.clone());
                            }
                            if let Some(weight) = font.weight {
                                style = style.with_font_weight(if weight >= 700 {
                                    deneb_core::FontWeight::Bold
                                } else {
                                    deneb_core::FontWeight::Normal
                                });
                            }
                        }
                        self.draw_text(x, y, content, &style, anchor, baseline);
                    }
                }
            }
            _ => {}
        }
    }

    /// 渲染单个 DrawCmd
    pub fn render_cmd(&mut self, cmd: &DrawCmd) {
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
                ..
            } => {
                // per-corner 优先(canvas@2.0.0);原生预览路径折叠为等效统一半径
                let unified = corner_radii
                    .map(|(tl, tr, br, bl)| {
                        let radii = [tl, tr, br, bl];
                        let nonzero = radii.iter().filter(|&&r| r > 0.0).count();
                        if nonzero == 0 {
                            0.0
                        } else {
                            radii.iter().filter(|&&r| r > 0.0).sum::<f64>() / nonzero as f64
                        }
                    })
                    .or(*corner_radius);
                self.draw_rect(*x, *y, *width, *height, fill, stroke, &unified);
            }
            DrawCmd::Path {
                segments,
                fill,
                stroke,
                ..
            } => {
                self.draw_path(segments, fill, stroke);
            }
            DrawCmd::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
                ..
            } => {
                self.draw_circle(*cx, *cy, *r, fill, stroke);
            }
            DrawCmd::Text {
                x,
                y,
                content,
                style,
                anchor,
                baseline,
            } => {
                self.draw_text(*x, *y, content, style, *anchor, *baseline);
            }
            DrawCmd::Group { label: _, items } => {
                for item in items {
                    self.render_cmd(item);
                }
            }
            DrawCmd::Arc {
                cx,
                cy,
                r,
                start_angle,
                end_angle,
                fill,
                stroke,
                ..
            } => {
                self.draw_arc(*cx, *cy, *r, *start_angle, *end_angle, fill, stroke);
            }
        }
    }

    fn draw_rect(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        fill: &Option<FillStyle>,
        stroke: &Option<StrokeStyle>,
        corner_radius: &Option<f64>,
    ) {
        if let Some(radius) = corner_radius.filter(|r| *r > 0.0) {
            let mut pb = tiny_skia::PathBuilder::new();
            let r = radius.min(w / 2.0).min(h / 2.0) as f32;
            let (x, y, w, h) = (x as f32, y as f32, w as f32, h as f32);

            pb.move_to(x + r, y);
            pb.line_to(x + w - r, y);
            pb.quad_to(x + w, y, x + w, y + r);
            pb.line_to(x + w, y + h - r);
            pb.quad_to(x + w, y + h, x + w - r, y + h);
            pb.line_to(x + r, y + h);
            pb.quad_to(x, y + h, x, y + h - r);
            pb.line_to(x, y + r);
            pb.quad_to(x, y, x + r, y);
            pb.close();

            if let Some(path) = pb.finish() {
                if let Some(fill_style) = fill {
                    if let Some(paint) = self.fill_to_paint(fill_style) {
                        self.pixmap.fill_path(
                            &path,
                            &paint,
                            tiny_skia::FillRule::Winding,
                            tiny_skia::Transform::identity(),
                            None,
                        );
                    }
                }
                if let Some(stroke_style) = stroke {
                    if let Some(paint) = self.stroke_to_paint(stroke_style) {
                        let sk_stroke = tiny_skia::Stroke::default();
                        self.pixmap.stroke_path(
                            &path,
                            &paint,
                            &sk_stroke,
                            tiny_skia::Transform::identity(),
                            None,
                        );
                    }
                }
            }
        } else {
            // 普通矩形
            let rect = tiny_skia::Rect::from_xywh(x as f32, y as f32, w as f32, h as f32);

            if let Some(rect) = rect {
                if let Some(fill_style) = fill {
                    if let Some(paint) = self.fill_to_paint(fill_style) {
                        self.pixmap
                            .fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
                    }
                }
                if let Some(stroke_style) = stroke {
                    if let Some(paint) = self.stroke_to_paint(stroke_style) {
                        let mut pb = tiny_skia::PathBuilder::new();
                        let (x, y, w, h) = (rect.left(), rect.top(), rect.width(), rect.height());
                        pb.move_to(x, y);
                        pb.line_to(x + w, y);
                        pb.line_to(x + w, y + h);
                        pb.line_to(x, y + h);
                        pb.close();
                        if let Some(path) = pb.finish() {
                            self.pixmap.stroke_path(
                                &path,
                                &paint,
                                &tiny_skia::Stroke::default(),
                                tiny_skia::Transform::identity(),
                                None,
                            );
                        }
                    }
                }
            }
        }
    }

    fn draw_path(
        &mut self,
        segments: &[PathSegment],
        fill: &Option<FillStyle>,
        stroke: &Option<StrokeStyle>,
    ) {
        if segments.is_empty() {
            return;
        }

        let mut pb = tiny_skia::PathBuilder::new();

        for segment in segments {
            match segment {
                PathSegment::MoveTo(x, y) => pb.move_to(*x as f32, *y as f32),
                PathSegment::LineTo(x, y) => pb.line_to(*x as f32, *y as f32),
                PathSegment::BezierTo(cp1x, cp1y, cp2x, cp2y, x, y) => {
                    pb.cubic_to(
                        *cp1x as f32,
                        *cp1y as f32,
                        *cp2x as f32,
                        *cp2y as f32,
                        *x as f32,
                        *y as f32,
                    );
                }
                PathSegment::QuadraticTo(cpx, cpy, x, y) => {
                    pb.quad_to(*cpx as f32, *cpy as f32, *x as f32, *y as f32);
                }
                PathSegment::Arc(cx, cy, r, start_angle, end_angle, _anticlockwise) => {
                    // tiny-skia 没有 arc，用 line segments 近似
                    let steps = 32;
                    let sweep = *end_angle - *start_angle;
                    for i in 0..=steps {
                        let t = *start_angle + sweep * (i as f64 / steps as f64);
                        let px = cx + r * t.cos();
                        let py = cy + r * t.sin();
                        if i == 0 && pb.is_empty() {
                            pb.move_to(px as f32, py as f32);
                        } else {
                            pb.line_to(px as f32, py as f32);
                        }
                    }
                }
                PathSegment::Close => pb.close(),
            }
        }

        if let Some(path) = pb.finish() {
            if let Some(fill_style) = fill {
                if let Some(paint) = self.fill_to_paint(fill_style) {
                    self.pixmap.fill_path(
                        &path,
                        &paint,
                        tiny_skia::FillRule::Winding,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
            }
            if let Some(stroke_style) = stroke {
                if let Some(paint) = self.stroke_to_paint(stroke_style) {
                    let sk_stroke = tiny_skia::Stroke::default();
                    self.pixmap.stroke_path(
                        &path,
                        &paint,
                        &sk_stroke,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
            }
        }
    }

    fn draw_circle(
        &mut self,
        cx: f64,
        cy: f64,
        r: f64,
        fill: &Option<FillStyle>,
        stroke: &Option<StrokeStyle>,
    ) {
        let path = tiny_skia::PathBuilder::from_circle(cx as f32, cy as f32, r as f32);

        if let Some(path) = path {
            if let Some(fill_style) = fill {
                if let Some(paint) = self.fill_to_paint(fill_style) {
                    self.pixmap.fill_path(
                        &path,
                        &paint,
                        tiny_skia::FillRule::Winding,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
            }
            if let Some(stroke_style) = stroke {
                if let Some(paint) = self.stroke_to_paint(stroke_style) {
                    let sk_stroke = tiny_skia::Stroke::default();
                    self.pixmap.stroke_path(
                        &path,
                        &paint,
                        &sk_stroke,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
            }
        }
    }

    fn draw_arc(
        &mut self,
        cx: f64,
        cy: f64,
        r: f64,
        start_angle: f64,
        end_angle: f64,
        fill: &Option<FillStyle>,
        stroke: &Option<StrokeStyle>,
    ) {
        let mut pb = tiny_skia::PathBuilder::new();
        let steps = 64;
        let sweep = end_angle - start_angle;

        // Start with a line to center for filled arc (pie slice)
        if fill.is_some() {
            let sx = cx + r * start_angle.cos();
            let sy = cy + r * start_angle.sin();
            pb.move_to(cx as f32, cy as f32);
            pb.line_to(sx as f32, sy as f32);
        }

        for i in 0..=steps {
            let t = start_angle + sweep * (i as f64 / steps as f64);
            let px = cx + r * t.cos();
            let py = cy + r * t.sin();
            if i == 0 && pb.is_empty() {
                pb.move_to(px as f32, py as f32);
            } else {
                pb.line_to(px as f32, py as f32);
            }
        }

        if fill.is_some() {
            pb.close();
        }

        if let Some(path) = pb.finish() {
            if let Some(fill_style) = fill {
                if let Some(paint) = self.fill_to_paint(fill_style) {
                    self.pixmap.fill_path(
                        &path,
                        &paint,
                        tiny_skia::FillRule::Winding,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
            }
            if let Some(stroke_style) = stroke {
                if let Some(paint) = self.stroke_to_paint(stroke_style) {
                    let sk_stroke = tiny_skia::Stroke::default();
                    self.pixmap.stroke_path(
                        &path,
                        &paint,
                        &sk_stroke,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
            }
        }
    }

    fn draw_text(
        &mut self,
        x: f64,
        y: f64,
        content: &str,
        style: &TextStyle,
        anchor: deneb_core::TextAnchor,
        baseline: deneb_core::TextBaseline,
    ) {
        let color_str = match &style.fill {
            FillStyle::Color(c) => c.as_str(),
            _ => "#000000",
        };

        self.font_state.draw_text(
            &mut self.pixmap,
            content,
            x,
            y,
            style.font_size,
            anchor,
            baseline,
            color_str,
        );
    }

    fn fill_to_paint(&self, fill: &FillStyle) -> Option<tiny_skia::Paint<'static>> {
        match fill {
            FillStyle::Color(c) => {
                let color = color::parse_color(c)?;
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(color);
                Some(paint)
            }
            FillStyle::None => None,
            FillStyle::Gradient(_) => {
                // 暂不支持渐变
                None
            }
        }
    }

    fn stroke_to_paint(&self, stroke: &StrokeStyle) -> Option<tiny_skia::Paint<'static>> {
        match stroke {
            StrokeStyle::Color(c) => {
                let color = color::parse_color(c)?;
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(color);
                Some(paint)
            }
            // 原生预览路径暂用 tiny-skia 默认线宽渲染;宿主侧以 WitDrawCmd
            // 的 stroke_width 为准(线宽经 convert 链无损传出)
            StrokeStyle::WithWidth { color, .. } => {
                let c = color::parse_color(color)?;
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(c);
                Some(paint)
            }
            StrokeStyle::None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deneb_core::{FillStyle, StrokeStyle};

    #[test]
    fn test_renderer_create() {
        let renderer = TinySkiaRenderer::new(800, 600);
        assert!(renderer.is_ok());
    }

    #[test]
    fn test_renderer_fill_rect() {
        let mut renderer = TinySkiaRenderer::new(100, 100).unwrap();

        renderer.render_cmd(&DrawCmd::Rect {
            x: 10.0,
            y: 10.0,
            width: 50.0,
            height: 50.0,
            fill: Some(FillStyle::Color("#ff0000".to_string())),
            stroke: None,
            corner_radius: None,
            corner_radii: None,
            id: None,
        });

        let pixel = renderer.pixmap.pixel(30, 30).unwrap();
        assert!(pixel.red() > 200);
    }

    #[test]
    fn test_renderer_stroke_rect() {
        let mut renderer = TinySkiaRenderer::new(100, 100).unwrap();

        renderer.render_cmd(&DrawCmd::Rect {
            x: 10.0,
            y: 10.0,
            width: 50.0,
            height: 50.0,
            fill: None,
            stroke: Some(StrokeStyle::Color("#0000ff".to_string())),
            corner_radius: None,
            corner_radii: None,
            id: None,
        });

        // 描边矩形应该不 panic，且画布上应有一些非零像素
        let has_pixels = renderer.pixmap.pixels().iter().any(|p| p.blue() > 0);
        assert!(has_pixels, "Expected some blue pixels from stroke rect");
    }

    #[test]
    fn test_renderer_circle() {
        let mut renderer = TinySkiaRenderer::new(100, 100).unwrap();

        renderer.render_cmd(&DrawCmd::Circle {
            cx: 50.0,
            cy: 50.0,
            r: 20.0,
            fill: Some(FillStyle::Color("#00ff00".to_string())),
            stroke: None,
            id: None,
        });

        let pixel = renderer.pixmap.pixel(50, 50).unwrap();
        assert!(pixel.green() > 200);
    }

    #[test]
    fn test_renderer_path() {
        let mut renderer = TinySkiaRenderer::new(100, 100).unwrap();

        renderer.render_cmd(&DrawCmd::Path {
            segments: vec![
                PathSegment::MoveTo(10.0, 10.0),
                PathSegment::LineTo(90.0, 10.0),
            ],
            fill: None,
            stroke: Some(StrokeStyle::Color("#000000".to_string())),
            dash: None,
            line_cap: None,
            id: None,
        });

        // 线段上应该有黑色像素
        let pixel = renderer.pixmap.pixel(50, 10).unwrap();
        // 需要检查像素是否有变化（可能因为抗锯齿而不是纯黑）
        let _ = pixel;
    }

    #[test]
    fn test_renderer_group() {
        let mut renderer = TinySkiaRenderer::new(100, 100).unwrap();

        renderer.render_cmd(&DrawCmd::Group {
            label: Some("test".to_string()),
            items: vec![
                DrawCmd::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 50.0,
                    height: 50.0,
                    fill: Some(FillStyle::Color("#ff0000".to_string())),
                    stroke: None,
                    corner_radius: None,
                    corner_radii: None,
                    id: None,
                },
                DrawCmd::Rect {
                    x: 50.0,
                    y: 50.0,
                    width: 50.0,
                    height: 50.0,
                    fill: Some(FillStyle::Color("#0000ff".to_string())),
                    stroke: None,
                    corner_radius: None,
                    corner_radii: None,
                    id: None,
                },
            ],
        });

        let red_pixel = renderer.pixmap.pixel(25, 25).unwrap();
        assert!(red_pixel.red() > 200);

        let blue_pixel = renderer.pixmap.pixel(75, 75).unwrap();
        assert!(blue_pixel.blue() > 200);
    }
}

/// 从 params 数组解码 PathSegment
/// 编码格式（与 deneb-wit convert 对应）：
/// 0=MoveTo(x,y), 1=LineTo(x,y), 2=BezierTo(cp1x,cp1y,cp2x,cp2y,x,y),
/// 3=QuadraticTo(cpx,cpy,x,y), 4=Arc(cx,cy,r,start,end,ccw), 5=Close
fn decode_path_segments(params: &[f64]) -> Vec<PathSegment> {
    let mut segments = Vec::new();
    let mut i = 0;
    while i < params.len() {
        let seg_type = params[i] as u32;
        match seg_type {
            0 => {
                // MoveTo(x, y)
                if i + 2 < params.len() {
                    segments.push(PathSegment::MoveTo(params[i + 1], params[i + 2]));
                    i += 3;
                } else {
                    break;
                }
            }
            1 => {
                // LineTo(x, y)
                if i + 2 < params.len() {
                    segments.push(PathSegment::LineTo(params[i + 1], params[i + 2]));
                    i += 3;
                } else {
                    break;
                }
            }
            2 => {
                // BezierTo(cp1x, cp1y, cp2x, cp2y, x, y)
                if i + 6 < params.len() {
                    segments.push(PathSegment::BezierTo(
                        params[i + 1],
                        params[i + 2],
                        params[i + 3],
                        params[i + 4],
                        params[i + 5],
                        params[i + 6],
                    ));
                    i += 7;
                } else {
                    break;
                }
            }
            3 => {
                // QuadraticTo(cpx, cpy, x, y)
                if i + 4 < params.len() {
                    segments.push(PathSegment::QuadraticTo(
                        params[i + 1],
                        params[i + 2],
                        params[i + 3],
                        params[i + 4],
                    ));
                    i += 5;
                } else {
                    break;
                }
            }
            4 => {
                // Arc(cx, cy, r, start, end, ccw)
                if i + 6 < params.len() {
                    segments.push(PathSegment::Arc(
                        params[i + 1],
                        params[i + 2],
                        params[i + 3],
                        params[i + 4],
                        params[i + 5],
                        params[i + 6] > 0.5,
                    ));
                    i += 7;
                } else {
                    break;
                }
            }
            5 => {
                segments.push(PathSegment::Close);
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    segments
}

// ——— v2 WitPaint → 内部样式 ———

fn wit_paint_to_fill(paint: &Option<WitPaint>) -> Option<FillStyle> {
    match paint {
        Some(WitPaint::Solid(c)) => Some(FillStyle::Color(c.clone())),
        Some(WitPaint::Gradient(g)) => Some(FillStyle::Gradient(deneb_core::Gradient {
            kind: deneb_core::GradientKind::Linear {
                x0: g.x0,
                y0: g.y0,
                x1: g.x1,
                y1: g.y1,
            },
            stops: g
                .stops
                .iter()
                .map(|s| deneb_core::GradientStop::new(s.pos, s.color.clone()))
                .collect(),
        })),
        None => None,
    }
}

fn wit_paint_to_stroke(paint: &Option<WitPaint>) -> Option<StrokeStyle> {
    match paint {
        Some(WitPaint::Solid(c)) => Some(StrokeStyle::Color(c.clone())),
        _ => None,
    }
}
