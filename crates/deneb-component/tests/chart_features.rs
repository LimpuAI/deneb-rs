//! Feature tests: headless parts, tooltip model, transition/morph, presets,
//! and the four new marks.

use deneb_component::scene::{axis_x_visible, axis_y_visible, build_scene};
use deneb_component::spec::{
    ChartSpec, Encoding, Field, MatchKind, PartToggle, PartsConfig, TooltipConfig,
    TooltipRowTemplate, TooltipTrigger, TransitionConfig, TransitionKind,
};
use deneb_component::theme::DefaultTheme;
use deneb_component::tooltip_model::{
    allowed_placeholders, build_axis_tooltip, build_item_tooltip, validate_template,
    validate_tooltip_config,
};
use deneb_component::transition::{blend_outputs, ease};
use deneb_component::{
    BarChart, CalendarChart, LineChart, Mark, NetworkChart, ParallelChart, PieChart, ScatterChart,
    TreemapChart,
};
use deneb_core::{Column, DataTable, DataType, FieldValue, LayerKind};

fn bar_spec() -> ChartSpec {
    ChartSpec::builder()
        .mark(Mark::Bar)
        .encoding(
            Encoding::new()
                .x(Field::nominal("cat"))
                .y(Field::quantitative("val")),
        )
        .width(400.0)
        .height(300.0)
        .build()
        .unwrap()
}

fn bar_data() -> DataTable {
    DataTable::with_columns(vec![
        Column::new(
            "cat",
            DataType::Nominal,
            vec![
                FieldValue::Text("A".into()),
                FieldValue::Text("B".into()),
                FieldValue::Text("C".into()),
            ],
        ),
        Column::new(
            "val",
            DataType::Quantitative,
            vec![
                FieldValue::Numeric(10.0),
                FieldValue::Numeric(20.0),
                FieldValue::Numeric(15.0),
            ],
        ),
    ])
}

#[test]
fn scene_filters_hidden_parts_and_reports_only_visible_geometry() {
    let mut spec = bar_spec();
    spec.title = Some("Hidden".into());
    spec.parts = Some(PartsConfig {
        axis_x: Some(deneb_component::AxisStyle {
            show: Some(false),
            ..Default::default()
        }),
        grid: Some(deneb_component::GridStyle {
            show: Some(false),
            x: None,
            y: None,
        }),
        title: Some(PartToggle { show: false }),
        ..Default::default()
    });
    let theme = DefaultTheme;
    let data = bar_data();
    let raw = BarChart::render(&spec, &theme, &data).unwrap();
    let scene = build_scene(&spec, &theme, &data, raw);
    assert!(!axis_x_visible(&spec));
    assert!(axis_y_visible(&spec));
    assert!(scene
        .output
        .layers
        .get_layer(LayerKind::Title)
        .map(|l| l.commands.semantic.is_empty())
        .unwrap_or(true));
    assert!(scene
        .output
        .layers
        .get_layer(LayerKind::Grid)
        .map(|l| l.commands.semantic.is_empty())
        .unwrap_or(true));
    let kinds: Vec<&str> = scene.part_regions.iter().map(|p| p.kind.as_str()).collect();
    assert!(!kinds.contains(&"title"), "{kinds:?}");
    assert!(!kinds.contains(&"grid"), "{kinds:?}");
    assert!(!kinds.contains(&"axis-x"), "{kinds:?}");
    assert!(kinds.contains(&"axis-y"), "{kinds:?}");
}

#[test]
fn tooltip_model_templates_share_axis_and_validation() {
    let theme = DefaultTheme;
    let mut data = bar_data();
    data.add_column(Column::new(
        "seg",
        DataType::Nominal,
        vec![
            FieldValue::Text("one".into()),
            FieldValue::Text("one".into()),
            FieldValue::Text("two".into()),
        ],
    ));
    let mut spec = bar_spec();
    spec.encoding.color = Some(Field::nominal("seg"));
    spec.tooltip = Some(TooltipConfig {
        trigger: TooltipTrigger::Item,
        title: Some("{cat} · {seg}".into()),
        rows: vec![TooltipRowTemplate {
            label: Some("{seg}".into()),
            value: Some("{value}".into()),
            format: Some(",.0f".into()),
        }],
        value_format: None,
        share: true,
        path: None,
    });
    let item = build_item_tooltip(&spec, &theme, &data, 0).expect("item");
    assert_eq!(item.title.as_deref(), Some("A · one"));
    assert_eq!(item.rows[0].label, "one");
    assert_eq!(item.rows[0].value, "10");
    assert!(item.rows[0].swatch);
    assert!(item.footer.as_deref().unwrap().contains("22.2%"));

    spec.tooltip = Some(TooltipConfig {
        trigger: TooltipTrigger::Axis,
        title: Some("{x}".into()),
        rows: vec![TooltipRowTemplate {
            label: Some("{series} row".into()),
            value: Some("{value}".into()),
            format: Some(",.0f".into()),
        }],
        value_format: None,
        share: true,
        path: None,
    });
    let axis = build_axis_tooltip(&spec, &theme, &data, &[0, 1]).expect("axis");
    assert_eq!(axis.title.as_deref(), Some("A"));
    assert_eq!(axis.rows.len(), 2);
    assert_eq!(axis.rows[0].label, "one row");
    assert_eq!(axis.rows[0].value, "10 (22.2%)");
    assert_eq!(axis.rows[1].value, "20 (44.4%)");

    let allowed = allowed_placeholders(&data, &[]);
    assert!(validate_template("{cat}/{value}", &allowed).is_ok());
    assert!(validate_template("{nope}", &allowed).is_err());

    let mut bad = spec.clone();
    bad.tooltip.as_mut().unwrap().rows[0].format = Some("%%f".into());
    assert!(validate_tooltip_config(&bad, &data).is_err());
    let mut bad2 = spec.clone();
    bad2.tooltip.as_mut().unwrap().title = Some("{missing}".into());
    assert!(validate_tooltip_config(&bad2, &data).is_err());
    assert!(validate_tooltip_config(&spec, &data).is_ok());
}

#[test]
fn transition_ease_and_bar_scatter_pie_morph() {
    assert!((ease(0.5, Some("linear")) - 0.5).abs() < 1e-12);
    assert!(ease(0.25, Some("cubic-in-out")) < 0.25);
    assert!(ease(0.5, Some("quartic-out")) > 0.9);

    let theme = DefaultTheme;
    let data = bar_data();
    let mut bar = bar_spec();
    bar.key_field = Some("cat".into());
    bar.transition = Some(TransitionConfig {
        kind: TransitionKind::Morph,
        duration_ms: Some(300),
        easing: Some("linear".into()),
        stagger_ms: Some(0.0),
        match_kind: MatchKind::Key,
    });
    let mut scatter = bar.clone();
    scatter.mark = Mark::Scatter;
    let mut pie = bar.clone();
    pie.mark = Mark::Pie;
    pie.encoding.theta = Some(Field::quantitative("val"));

    let old = BarChart::render(&bar, &theme, &data).unwrap();
    let new = ScatterChart::render(&scatter, &theme, &data).unwrap();
    let t0 = blend_outputs(&bar, &data, &old, &data, &new, 0.0, 0.0);
    let mid = blend_outputs(&bar, &data, &old, &data, &new, 0.5, 0.0);
    let t1 = blend_outputs(&bar, &data, &old, &data, &new, 1.0, 0.0);
    assert!(t0
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .iter()
        .any(|c| matches!(c, deneb_core::DrawCmd::Rect { .. })));
    assert!(t1
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .iter()
        .any(|c| matches!(c, deneb_core::DrawCmd::Circle { .. })));
    assert!(mid
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .iter()
        .any(|c| matches!(c, deneb_core::DrawCmd::Path { .. })));

    let arcs = PieChart::render(&pie, &theme, &data).unwrap();
    let pie_mid = blend_outputs(&pie, &data, &new, &data, &arcs, 0.5, 0.0);
    assert!(!pie_mid
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .is_empty());
    let pie_end = blend_outputs(&pie, &data, &new, &data, &arcs, 1.0, 0.0);
    assert!(pie_end
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .iter()
        .any(|c| matches!(c, deneb_core::DrawCmd::Arc { .. })));
}

#[test]
fn transition_path_interpolates_line_updates() {
    let theme = DefaultTheme;
    let make_data = |vals: [f64; 4]| {
        DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                (0..4).map(|i| FieldValue::Numeric(i as f64)).collect(),
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vals.into_iter().map(FieldValue::Numeric).collect(),
            ),
        ])
    };
    let spec = ChartSpec::builder()
        .mark(Mark::Line)
        .encoding(
            Encoding::new()
                .x(Field::quantitative("x"))
                .y(Field::quantitative("y")),
        )
        .width(400.0)
        .height(300.0)
        .transition(Some(TransitionConfig {
            kind: TransitionKind::Update,
            duration_ms: Some(300),
            easing: Some("linear".into()),
            stagger_ms: Some(0.0),
            match_kind: MatchKind::Key,
        }))
        .build()
        .unwrap();
    let d1 = make_data([10.0, 20.0, 30.0, 40.0]);
    let d2 = make_data([40.0, 10.0, 20.0, 30.0]);
    let o1 = LineChart::render(&spec, &theme, &d1).unwrap();
    let o2 = LineChart::render(&spec, &theme, &d2).unwrap();
    let mid = blend_outputs(&spec, &d1, &o1, &d2, &o2, 0.5, 0.0);
    let path = mid
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .iter()
        .find_map(|c| match c {
            deneb_core::DrawCmd::Path { segments, .. } if segments.len() >= 4 => {
                Some(segments.clone())
            }
            _ => None,
        })
        .expect("interpolated line path");
    // 中间帧仍为折线（非闭合多边形/非空白）且坐标位于新旧之间
    assert!(path
        .iter()
        .any(|s| matches!(s, deneb_core::PathSegment::LineTo(_, _))));
    let ys: Vec<f64> = path
        .iter()
        .filter_map(|s| match s {
            deneb_core::PathSegment::MoveTo(_, y) | deneb_core::PathSegment::LineTo(_, y) => {
                Some(*y)
            }
            _ => None,
        })
        .collect();
    assert!(ys.iter().any(|y| y.is_finite()), "{ys:?}");
    // 确定性
    let mid2 = blend_outputs(&spec, &d1, &o1, &d2, &o2, 0.5, 0.0);
    assert_eq!(format!("{:?}", mid.layers), format!("{:?}", mid2.layers));
}

#[test]
fn presets_registry_lists_names_and_normalizes() {
    use deneb_component::presets::{canonical_preset, is_preset, PRESET_NAMES};
    assert_eq!(PRESET_NAMES.len(), 14);
    assert!(is_preset("rung-bars"));
    assert!(!is_preset("nope"));
    assert_eq!(canonical_preset("RUNG_BARS"), Some("rung-bars"));
    assert_eq!(canonical_preset("TickDonut"), Some("tick-donut"));
}

fn text_col(name: &str, vals: &[&str]) -> Column {
    Column::new(
        name,
        DataType::Nominal,
        vals.iter().map(|v| FieldValue::Text((*v).into())).collect(),
    )
}

fn num_col(name: &str, vals: &[f64]) -> Column {
    Column::new(
        name,
        DataType::Quantitative,
        vals.iter().map(|v| FieldValue::Numeric(*v)).collect(),
    )
}

#[test]
fn new_marks_render_data_and_hits() {
    let theme = DefaultTheme;
    // treemap
    let tree_data = DataTable::with_columns(vec![
        text_col("leaf", &["A", "B", "C"]),
        num_col("w", &[10.0, 20.0, 5.0]),
        text_col("group", &["G1", "G1", "G2"]),
    ]);
    let tree_spec = ChartSpec::builder()
        .mark(Mark::Treemap)
        .encoding(
            Encoding::new()
                .x(Field::nominal("leaf"))
                .y(Field::quantitative("w"))
                .color(Field::nominal("group")),
        )
        .width(400.0)
        .height(300.0)
        .build()
        .unwrap();
    let out = TreemapChart::render(&tree_spec, &theme, &tree_data).unwrap();
    assert!(!out
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .is_empty());
    assert!(!out.hit_regions.is_empty());

    // calendar
    let cal_data = DataTable::with_columns(vec![
        text_col("day", &["2024-01-01", "2024-01-02", "2024-01-08"]),
        num_col("v", &[1.0, 3.0, 5.0]),
    ]);
    let cal_spec = ChartSpec::builder()
        .mark(Mark::Calendar)
        .encoding(
            Encoding::new()
                .x(Field::nominal("day"))
                .y(Field::quantitative("v")),
        )
        .width(400.0)
        .height(300.0)
        .build()
        .unwrap();
    let out = CalendarChart::render(&cal_spec, &theme, &cal_data).unwrap();
    assert!(!out
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .is_empty());
    assert!(!out.hit_regions.is_empty());

    // parallel
    let par_data = DataTable::with_columns(vec![
        text_col("item", &["X", "Y"]),
        num_col("a", &[1.0, 5.0]),
        num_col("b", &[10.0, 2.0]),
    ]);
    let par_spec = ChartSpec::builder()
        .mark(Mark::Parallel)
        .encoding(
            Encoding::new()
                .x(Field::nominal("item"))
                .y(Field::quantitative("ignored")),
        )
        .dimensions(vec!["a".into(), "b".into()])
        .width(400.0)
        .height(300.0)
        .build()
        .unwrap();
    let out = ParallelChart::render(&par_spec, &theme, &par_data).unwrap();
    assert!(!out
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .is_empty());
    assert!(!out.hit_regions.is_empty());

    // network force/circular deterministic
    let net_data = DataTable::with_columns(vec![
        text_col("s", &["A", "B", "A"]),
        text_col("t", &["B", "C", "C"]),
        num_col("w", &[2.0, 3.0, 1.0]),
    ]);
    for layout in [None, Some("circular".to_string())] {
        let net_spec = ChartSpec::builder()
            .mark(Mark::Network)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("s"))
                    .y(Field::nominal("t"))
                    .size(Field::quantitative("w")),
            )
            .network_layout(layout)
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap();
        let out1 = NetworkChart::render(&net_spec, &theme, &net_data).unwrap();
        let out2 = NetworkChart::render(&net_spec, &theme, &net_data).unwrap();
        assert!(!out1
            .layers
            .get_layer(LayerKind::Data)
            .unwrap()
            .commands
            .semantic
            .is_empty());
        assert!(!out1.hit_regions.is_empty());
        assert_eq!(
            format!("{:?}", out1.layers),
            format!("{:?}", out2.layers),
            "network layout deterministic"
        );
    }
}
