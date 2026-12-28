//! WASM host — 通过 wasmtime 加载 deneb-viz WASI Component 并调用渲染

use deneb_wit::wit_types::*;

// wasmtime bindgen! 宏从 WIT 生成 host 端绑定
wasmtime::component::bindgen!({
    path: "../deneb-wit/wit",
    world: "deneb-viz",
});

use echodawn::canvas::draw::Paint as BgPaint;
use exports::deneb::viz::chart_renderer::{
    ChartSpec as BgChartSpec, DrawCmd as BgDrawCmd, HitRegion as BgHitRegion,
    InteractionState as BgInteractionState, Layer as BgLayer, RenderResult as BgRenderResult,
};
use exports::deneb::viz::data_parser::{DataTable as BgDataTable, FieldValue as BgFieldValue};
use limpuai::data::types::DataTable as LimpuDataTable;

/// WASM 组件加载或调用错误
#[derive(Debug)]
pub enum WasmHostError {
    Engine(String),
    ComponentLoad(String),
    Instantiate(String),
    Call(String),
}

impl std::fmt::Display for WasmHostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WasmHostError::Engine(s) => write!(f, "Engine error: {}", s),
            WasmHostError::ComponentLoad(s) => write!(f, "Component load error: {}", s),
            WasmHostError::Instantiate(s) => write!(f, "Instantiate error: {}", s),
            WasmHostError::Call(s) => write!(f, "Call error: {}", s),
        }
    }
}

impl std::error::Error for WasmHostError {}

/// WASI 状态 — 每个 store 的 WASI 上下文
struct WasiState {
    ctx: wasmtime_wasi::WasiCtx,
    table: wasmtime::component::ResourceTable,
}

impl wasmtime_wasi::WasiView for WasiState {
    fn ctx(&mut self) -> wasmtime_wasi::WasiCtxView<'_> {
        wasmtime_wasi::WasiCtxView {
            ctx: &mut self.ctx,
            table: &mut self.table,
        }
    }
}

/// 解析器组件路径（可选）
#[derive(Default)]
pub struct ParserPaths {
    pub arrow: Option<String>,
    pub parquet: Option<String>,
}

impl ParserPaths {
    /// 从目录自动发现解析器 .wasm 文件
    pub fn from_dir(dir: &str) -> Self {
        let arrow = std::path::Path::new(dir)
            .join("limpuai_wit_arrow.wasm")
            .to_str()
            .filter(|p| std::path::Path::new(p).exists())
            .map(String::from);
        let parquet = std::path::Path::new(dir)
            .join("limpuai_wit_parquet.wasm")
            .to_str()
            .filter(|p| std::path::Path::new(p).exists())
            .map(String::from);
        Self { arrow, parquet }
    }
}

/// WASM host — 管理 WASI Component 生命周期
pub struct WasmHost {
    engine: wasmtime::Engine,
    store: wasmtime::Store<WasiState>,
    bindings: DenebViz,
}

impl WasmHost {
    /// 从 .wasm 文件加载并实例化（无 Arrow/Parquet 解析器）
    pub fn from_file(wasm_path: &str) -> Result<Self, WasmHostError> {
        Self::from_file_with_parsers(
            wasm_path,
            ParserPaths {
                arrow: None,
                parquet: None,
            },
        )
    }

    /// 从 .wasm 文件加载并实例化，可选提供解析器组件
    pub fn from_file_with_parsers(
        viz_wasm_path: &str,
        parser_paths: ParserPaths,
    ) -> Result<Self, WasmHostError> {
        let engine = wasmtime::Engine::new(wasmtime::Config::new().wasm_component_model(true))
            .map_err(|e| WasmHostError::Engine(e.to_string()))?;

        let viz_component = wasmtime::component::Component::from_file(&engine, viz_wasm_path)
            .map_err(|e| WasmHostError::ComponentLoad(e.to_string()))?;

        let mut linker = wasmtime::component::Linker::<WasiState>::new(&engine);

        wasmtime_wasi::p2::add_to_linker_sync(&mut linker)
            .map_err(|e| WasmHostError::Instantiate(format!("WASI linker: {}", e)))?;

        let wasi_ctx = wasmtime_wasi::WasiCtx::builder().inherit_stdio().build();

        let mut store = wasmtime::Store::new(
            &engine,
            WasiState {
                ctx: wasi_ctx,
                table: wasmtime::component::ResourceTable::new(),
            },
        );

        match parser_paths.arrow {
            Some(ref path) => {
                let func = Self::load_parser_func(
                    &engine,
                    &mut store,
                    &mut linker,
                    path,
                    "limpuai:data/arrow-parser",
                )?;
                linker
                    .instance("limpuai:data/arrow-parser")
                    .map_err(|e| WasmHostError::Instantiate(format!("arrow instance: {}", e)))?
                    .func_wrap(
                        "parse",
                        move |mut store: wasmtime::StoreContextMut<'_, WasiState>,
                              (data,): (Vec<u8>,)| {
                            let typed_fn = func
                                .typed::<(Vec<u8>,), (Result<LimpuDataTable, String>,)>(&mut store)
                                .map_err(|e| wasmtime::Error::msg(e.to_string()))?;
                            let result = typed_fn
                                .call(&mut store, (data,))
                                .map_err(|e| wasmtime::Error::msg(e.to_string()))?;
                            Ok(result)
                        },
                    )
                    .map_err(|e| WasmHostError::Instantiate(format!("arrow func: {}", e)))?;
            }
            None => {
                Self::register_stub(&mut linker, "limpuai:data/arrow-parser", "Arrow")?;
            }
        }

        match parser_paths.parquet {
            Some(ref path) => {
                let func = Self::load_parser_func(
                    &engine,
                    &mut store,
                    &mut linker,
                    path,
                    "limpuai:data/parquet-parser",
                )?;
                linker
                    .instance("limpuai:data/parquet-parser")
                    .map_err(|e| WasmHostError::Instantiate(format!("parquet instance: {}", e)))?
                    .func_wrap(
                        "parse",
                        move |mut store: wasmtime::StoreContextMut<'_, WasiState>,
                              (data,): (Vec<u8>,)| {
                            let typed_fn = func
                                .typed::<(Vec<u8>,), (Result<LimpuDataTable, String>,)>(&mut store)
                                .map_err(|e| wasmtime::Error::msg(e.to_string()))?;
                            let result = typed_fn
                                .call(&mut store, (data,))
                                .map_err(|e| wasmtime::Error::msg(e.to_string()))?;
                            Ok(result)
                        },
                    )
                    .map_err(|e| WasmHostError::Instantiate(format!("parquet func: {}", e)))?;
            }
            None => {
                Self::register_stub(&mut linker, "limpuai:data/parquet-parser", "Parquet")?;
            }
        }

        let bindings = DenebViz::instantiate(&mut store, &viz_component, &linker)
            .map_err(|e| WasmHostError::Instantiate(format!("Instantiate: {}", e)))?;

        Ok(Self {
            engine,
            store,
            bindings,
        })
    }

    /// 加载解析器组件，实例化并返回其 parse 导出函数
    fn load_parser_func(
        engine: &wasmtime::Engine,
        store: &mut wasmtime::Store<WasiState>,
        linker: &mut wasmtime::component::Linker<WasiState>,
        wasm_path: &str,
        instance_name: &str,
    ) -> Result<wasmtime::component::Func, WasmHostError> {
        let component = wasmtime::component::Component::from_file(engine, wasm_path)
            .map_err(|e| WasmHostError::ComponentLoad(format!("{}: {}", instance_name, e)))?;
        let root = linker.instantiate(&mut *store, &component).map_err(|e| {
            WasmHostError::Instantiate(format!("{} instantiate: {}", instance_name, e))
        })?;
        let instance_idx = root
            .get_export_index(&mut *store, None, instance_name)
            .ok_or_else(|| {
                WasmHostError::Instantiate(format!("nested instance '{}' not found", instance_name))
            })?;
        let func_idx = root
            .get_export_index(&mut *store, Some(&instance_idx), "parse")
            .ok_or_else(|| {
                WasmHostError::Instantiate(format!("{}: export 'parse' not found", instance_name))
            })?;
        root.get_func(&mut *store, &func_idx).ok_or_else(|| {
            WasmHostError::Instantiate(format!("{}: 'parse' is not a function", instance_name))
        })
    }

    /// 注册 stub 解析器（未提供 .wasm 时使用）
    fn register_stub(
        linker: &mut wasmtime::component::Linker<WasiState>,
        instance_name: &str,
        label: &str,
    ) -> Result<(), WasmHostError> {
        let msg = format!("{} parser not available (no .wasm provided)", label);
        linker
            .instance(instance_name)
            .map_err(|e| WasmHostError::Instantiate(format!("{} stub: {}", label, e)))?
            .func_wrap(
                "parse",
                move |_: wasmtime::StoreContextMut<'_, WasiState>, (_data,): (Vec<u8>,)| {
                    let r: Result<LimpuDataTable, String> = Err(msg.clone());
                    Ok((r,))
                },
            )
            .map_err(|e| WasmHostError::Instantiate(format!("{} stub func: {}", label, e)))?;
        Ok(())
    }

    /// 调用组件的 parse-csv 函数
    pub fn parse_csv(&mut self, data: &[u8]) -> Result<WitDataTable, WasmHostError> {
        let result = self
            .bindings
            .deneb_viz_data_parser()
            .call_parse_csv(&mut self.store, data)
            .map_err(|e: wasmtime::Error| WasmHostError::Call(e.to_string()))?
            .map_err(|e: String| WasmHostError::Call(format!("parse_csv: {}", e)))?;

        Ok(bg_to_wit_data_table(result))
    }

    /// 调用组件的 parse-json 函数
    pub fn parse_json(&mut self, data: &[u8]) -> Result<WitDataTable, WasmHostError> {
        let result = self
            .bindings
            .deneb_viz_data_parser()
            .call_parse_json(&mut self.store, data)
            .map_err(|e: wasmtime::Error| WasmHostError::Call(e.to_string()))?
            .map_err(|e: String| WasmHostError::Call(format!("parse_json: {}", e)))?;

        Ok(bg_to_wit_data_table(result))
    }

    /// 调用组件的 parse-arrow 函数
    pub fn parse_arrow(&mut self, data: &[u8]) -> Result<WitDataTable, WasmHostError> {
        let result = self
            .bindings
            .deneb_viz_data_parser()
            .call_parse_arrow(&mut self.store, data)
            .map_err(|e: wasmtime::Error| WasmHostError::Call(e.to_string()))?
            .map_err(|e: String| WasmHostError::Call(format!("parse_arrow: {}", e)))?;

        Ok(bg_to_wit_data_table(result))
    }

    /// 调用组件的 parse-parquet 函数
    pub fn parse_parquet(&mut self, data: &[u8]) -> Result<WitDataTable, WasmHostError> {
        let result = self
            .bindings
            .deneb_viz_data_parser()
            .call_parse_parquet(&mut self.store, data)
            .map_err(|e: wasmtime::Error| WasmHostError::Call(e.to_string()))?
            .map_err(|e: String| WasmHostError::Call(format!("parse_parquet: {}", e)))?;

        Ok(bg_to_wit_data_table(result))
    }

    /// 创建图表会话 resource(v2)— 返回 ResourceAny 句柄,方法经 chart() 包装调用
    pub fn create_chart(
        &mut self,
        spec: &WitChartSpec,
    ) -> Result<wasmtime::component::ResourceAny, WasmHostError> {
        let bg_spec = wit_to_bg_chart_spec(spec);
        self.bindings
            .deneb_viz_chart_renderer()
            .chart()
            .call_constructor(&mut self.store, &bg_spec, None)
            .map_err(|e: wasmtime::Error| WasmHostError::Call(format!("chart constructor: {}", e)))
    }

    /// 渲染图表(v2 兼容包装:单发语义 — 内部创建会话,渲染 t=1 稳态)
    pub fn render(
        &mut self,
        data: &[u8],
        format: &str,
        spec: &WitChartSpec,
    ) -> Result<WitRenderResult, WasmHostError> {
        let chart = self.create_chart(spec)?;
        let chart_api = self.bindings.deneb_viz_chart_renderer().chart();

        chart_api
            .call_update_data(&mut self.store, chart, data, format)
            .map_err(|e: wasmtime::Error| WasmHostError::Call(format!("update-data: {}", e)))?
            .map_err(|e: String| WasmHostError::Call(format!("update-data: {}", e)))?;

        let result = chart_api
            .call_render(&mut self.store, chart, 1.0)
            .map_err(|e: wasmtime::Error| WasmHostError::Call(format!("render: {}", e)))?
            .map_err(|e: String| WasmHostError::Call(format!("render: {}", e)))?;

        let _ = chart.resource_drop(&mut self.store);
        Ok(bg_to_wit_render_result(result))
    }

    /// 命中测试(v2:命中区走宿主侧 AABB)
    pub fn hit_test(
        &mut self,
        data: &[u8],
        format: &str,
        spec: &WitChartSpec,
        x: f64,
        y: f64,
        tolerance: f64,
    ) -> Result<Option<u32>, WasmHostError> {
        let chart = self.create_chart(spec)?;
        let chart_api = self.bindings.deneb_viz_chart_renderer().chart();
        chart_api
            .call_update_data(&mut self.store, chart, data, format)
            .map_err(|e: wasmtime::Error| WasmHostError::Call(format!("update-data: {}", e)))?
            .map_err(|e: String| WasmHostError::Call(format!("update-data: {}", e)))?;
        let regions = chart_api
            .call_hit_regions(&mut self.store, chart)
            .map_err(|e: wasmtime::Error| WasmHostError::Call(format!("hit-regions: {}", e)))?;
        let _ = chart.resource_drop(&mut self.store);
        Ok(deneb_wit::lib_mode::hit_test(
            &regions
                .into_iter()
                .map(bg_to_wit_hit_region)
                .collect::<Vec<_>>(),
            x,
            y,
            tolerance,
        ))
    }

    /// 获取 engine 引用
    pub fn engine(&self) -> &wasmtime::Engine {
        &self.engine
    }
}

// ——— bindgen 生成类型 → WitXxx ———

fn bg_to_wit_data_table(t: BgDataTable) -> WitDataTable {
    WitDataTable {
        columns: t
            .columns
            .into_iter()
            .map(|c| WitSchemaField {
                name: c.name,
                data_type: c.data_type,
            })
            .collect(),
        rows: t
            .rows
            .into_iter()
            .map(|row: Vec<BgFieldValue>| row.into_iter().map(bg_to_wit_field_value).collect())
            .collect(),
    }
}

fn bg_to_wit_field_value(v: BgFieldValue) -> WitFieldValue {
    match v {
        BgFieldValue::Numeric(f) => WitFieldValue::Numeric(f),
        BgFieldValue::Text(s) => WitFieldValue::Text(s),
        BgFieldValue::Timestamp(f) => WitFieldValue::Timestamp(f),
        BgFieldValue::Boolean(b) => WitFieldValue::Boolean(b),
        BgFieldValue::Null => WitFieldValue::Null,
    }
}

fn bg_to_wit_render_result(r: BgRenderResult) -> WitRenderResult {
    WitRenderResult {
        layers: r.layers.into_iter().map(bg_to_wit_layer).collect(),
        part_regions: Vec::new(),
    }
}

fn bg_to_wit_layer(l: BgLayer) -> WitLayer {
    WitLayer {
        kind: l.kind,
        dirty: l.dirty,
        z_index: l.z_index,
        commands: l.commands.into_iter().map(bg_to_wit_draw_cmd).collect(),
        opts: None,
    }
}

fn bg_to_wit_paint(p: Option<BgPaint>) -> Option<WitPaint> {
    p.map(|p| match p {
        BgPaint::Solid(c) => WitPaint::Solid(c),
        BgPaint::Gradient(g) => WitPaint::Gradient(WitLinearGradient {
            x0: g.x0,
            y0: g.y0,
            x1: g.x1,
            y1: g.y1,
            stops: g
                .stops
                .into_iter()
                .map(|s| WitGradientStop {
                    pos: s.pos,
                    color: s.color,
                })
                .collect(),
        }),
    })
}

fn bg_to_wit_draw_cmd(c: BgDrawCmd) -> WitDrawCmd {
    WitDrawCmd {
        cmd_type: c.cmd_type,
        params: c.params,
        fill: bg_to_wit_paint(c.fill),
        stroke: bg_to_wit_paint(c.stroke),
        stroke_width: c.stroke_width,
        corner_radius: c.corner_radius,
        corner_radii: None,
        dash: None,
        line_cap: None,
        shadow: c.shadow.map(|s| WitShadowDesc {
            offset_x: s.offset_x,
            offset_y: s.offset_y,
            blur: s.blur,
            spread: s.spread,
            color: s.color,
            alpha: s.alpha,
            width: s.width,
            height: s.height,
            rotation: s.rotation,
        }),
        text_content: c.text_content,
        font: c.font.map(|f| WitFontDesc {
            family: f.family,
            weight: f.weight,
            italic: f.italic,
            features: f.features,
        }),
        group_depth: c.group_depth,
        id: None,
        anims: Vec::new(), // demo 渲染不消费 Tier 2(宿主 echodawn 侧消费)
        fill_gradient_along: None,
    }
}

fn bg_to_wit_hit_region(r: BgHitRegion) -> WitHitRegion {
    WitHitRegion {
        index: r.index,
        series: r.series,
        bounds_x: r.bounds_x,
        bounds_y: r.bounds_y,
        bounds_w: r.bounds_w,
        bounds_h: r.bounds_h,
        datum: r.datum.into_iter().map(bg_to_wit_field_value).collect(),
        hover: None,
        ..Default::default()
    }
}

#[allow(dead_code)]
fn wit_to_bg_interaction(s: &WitInteractionState) -> BgInteractionState {
    BgInteractionState {
        hovered: s.hovered,
        selected: s.selected.clone(),
        viewport: None,
        hidden_series: Vec::new(),
        focused_series: None,
    }
}

// ——— WitXxx → bindgen 生成类型 ———

fn wit_to_bg_chart_spec(spec: &WitChartSpec) -> BgChartSpec {
    use exports::deneb::viz::chart_renderer as cr;
    BgChartSpec {
        mark: spec.mark.clone(),
        x_field: spec.x_field.clone(),
        y_field: spec.y_field.clone(),
        color_field: spec.color_field.clone(),
        open_field: spec.open_field.clone(),
        high_field: spec.high_field.clone(),
        low_field: spec.low_field.clone(),
        close_field: spec.close_field.clone(),
        theta_field: spec.theta_field.clone(),
        size_field: spec.size_field.clone(),
        width: spec.width,
        height: spec.height,
        title: spec.title.clone(),
        animation: spec.animation.as_ref().map(|a| {
            exports::deneb::viz::chart_renderer::AnimationConfig {
                enter_duration_ms: a.enter_duration_ms,
                stagger_ms: a.stagger_ms,
                easing: a.easing.clone(),
                disable: a.disable,
            }
        }),
        // v5 样式面
        series_style: spec
            .series_style
            .iter()
            .map(|s| cr::SeriesStyle {
                field_value: s.field_value.clone(),
                color: s.color.clone(),
                stroke_width: s.stroke_width,
                dash: s.dash.clone(),
                pattern: s.pattern.map(|p| match p {
                    deneb_wit::WitFillPattern::Solid => cr::FillPattern::Solid,
                    deneb_wit::WitFillPattern::Hatch => cr::FillPattern::Hatch,
                }),
                fill_opacity: s.fill_opacity,
                pattern_cap: s.pattern_cap,
                point: s.point,
                pattern_color: s.pattern_color.clone(),
                pattern_spacing: s.pattern_spacing,
                fill_gradient: None,
            })
            .collect(),
        reference_lines: spec
            .reference_lines
            .iter()
            .map(|rl| cr::ReferenceLine {
                axis: match rl.axis {
                    deneb_wit::WitReferenceAxis::X => cr::ReferenceAxis::X,
                    deneb_wit::WitReferenceAxis::Y => cr::ReferenceAxis::Y,
                },
                value: match rl.value {
                    deneb_wit::WitReferenceValue::Number(n) => cr::ReferenceValue::Number(n),
                    deneb_wit::WitReferenceValue::Now => cr::ReferenceValue::Now,
                },
                style: match rl.style {
                    deneb_wit::WitReferenceLineStyle::Dashed => cr::ReferenceLineStyle::Dashed,
                    deneb_wit::WitReferenceLineStyle::Solid => cr::ReferenceLineStyle::Solid,
                },
                color: rl.color.clone(),
                label: rl.label.clone(),
            })
            .collect(),
        axis_config: spec.axis_config.as_ref().map(|cfg| cr::AxisConfig {
            x: cfg.x.as_ref().map(|s| cr::AxisStyle {
                show: s.show,
                position: s.position.map(|p| match p {
                    deneb_wit::WitAxisPosition::Left => cr::AxisPosition::Left,
                    deneb_wit::WitAxisPosition::Right => cr::AxisPosition::Right,
                    deneb_wit::WitAxisPosition::Top => cr::AxisPosition::Top,
                    deneb_wit::WitAxisPosition::Bottom => cr::AxisPosition::Bottom,
                }),
                format: s.format.clone(),
                max: s.max,
                nice: s.nice,
                number_format: s.number_format.clone(),
                title: s.title.clone(),
                band_padding: s.band_padding,
                values: s.values.clone(),
                group_padding: s.group_padding,
                tick_count: s.tick_count,
                label_rotate: s.label_rotate,
                time_format: s.time_format.clone(),
                unit: s.unit.clone(),
            }),
            y: cfg.y.as_ref().map(|s| cr::AxisStyle {
                show: s.show,
                position: s.position.map(|p| match p {
                    deneb_wit::WitAxisPosition::Left => cr::AxisPosition::Left,
                    deneb_wit::WitAxisPosition::Right => cr::AxisPosition::Right,
                    deneb_wit::WitAxisPosition::Top => cr::AxisPosition::Top,
                    deneb_wit::WitAxisPosition::Bottom => cr::AxisPosition::Bottom,
                }),
                format: s.format.clone(),
                max: s.max,
                nice: s.nice,
                number_format: s.number_format.clone(),
                title: s.title.clone(),
                band_padding: s.band_padding,
                values: s.values.clone(),
                group_padding: s.group_padding,
                tick_count: s.tick_count,
                label_rotate: s.label_rotate,
                time_format: s.time_format.clone(),
                unit: s.unit.clone(),
            }),
            // v5 grid 面(show=false 全隐网格线;x/y 每轴声明恒胜全局;虚线节律走 theme.grid-dash)
            grid: cfg.grid.as_ref().map(|g| cr::GridStyle {
                show: g.show,
                x: g.x,
                y: g.y,
            }),
        }),
        // v5 标注/布局面（含值标注 padding/only）
        value_labels: spec.value_labels.as_ref().map(|vl| cr::ValueLabelsConfig {
            bubble: vl.bubble,
            color: vl.color.clone(),
            format: vl.format.clone(),
            font_size: vl.font_size,
            padding: vl.padding,
            only: vl.only.clone(),
        }),
        bar_radius: spec.bar_radius,
        margin: spec.margin.map(|(top, right, bottom, left)| cr::Margin {
            top,
            right,
            bottom,
            left,
        }),
        legend: spec.legend,
        font_size: spec.font_size,
        live: spec.live,
        interpolate: spec.interpolate.map(|m| match m {
            deneb_wit::WitInterpolateMethod::Linear => cr::InterpolateMethod::Linear,
            deneb_wit::WitInterpolateMethod::Monotone => cr::InterpolateMethod::Monotone,
            deneb_wit::WitInterpolateMethod::Step => cr::InterpolateMethod::Step,
            deneb_wit::WitInterpolateMethod::Basis => cr::InterpolateMethod::Basis,
        }),
        bar_mode: spec.bar_mode.map(|m| match m {
            deneb_wit::WitBarMode::Stack => cr::BarMode::Stack,
            deneb_wit::WitBarMode::Group => cr::BarMode::Group,
        }),
        key_field: spec.key_field.clone(),
        dimensions: spec.dimensions.clone(),
        network_layout: spec.network_layout.clone(),
        parts: None,
        transition: None,
        tooltip: None,
        zoom: None,
        preset: spec.preset.clone(),
        layers: Vec::new(),
        annotations: Vec::new(),
        color_scale: None,
        label_rules: Vec::new(),
        conditions: Vec::new(),
        viewport: None,
        hovered: None,
        selected: Vec::new(),
        hidden_series: Vec::new(),
        focused_series: None,
        mark_points: Vec::new(),
        mark_lines: Vec::new(),
        data_zoom: Vec::new(),
    }
}
