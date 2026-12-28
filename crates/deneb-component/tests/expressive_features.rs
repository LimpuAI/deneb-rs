//! 表现力扩展测试：注解、色阶、标签规则、条件样式、区间带/误差棒图层。

use deneb_component::chart::overlay::{render_band, render_error_bar};
use deneb_component::scene::build_scene;
use deneb_component::spec::{
    Annotation, ChartSpec, ColorScaleConfig, ConditionRule, Encoding, Field, LabelRule, Mark,
    OverlayLayer, ValueLabelsConfig,
};
use deneb_component::theme::{DefaultTheme, Theme};
use deneb_component::{BarChart, HeatmapChart, LineChart};
use deneb_core::{
    Column, DataTable, DataType, DrawCmd, FieldValue, LayerKind, PathSegment, StrokeStyle,
};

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

fn annotation(
    kind: &str,
    axis: Option<&str>,
    value: Option<f64>,
    value_to: Option<f64>,
    category: Option<&str>,
    y: Option<f64>,
    text: Option<&str>,
    id: Option<&str>,
) -> Annotation {
    Annotation {
        kind: kind.into(),
        axis: axis.map(str::to_string),
        value,
        value_to,
        x: None,
        y,
        category: category.map(str::to_string),
        text: text.map(str::to_string),
        color: None,
        fill_opacity: None,
        stroke_width: None,
        dash: None,
        position: None,
        id: id.map(str::to_string),
    }
}

#[test]
fn annotations_render_waterlines_bands_alignment_lines_and_callouts() {
    let spec = {
        let mut s = bar_spec();
        s.annotations = vec![
            annotation(
                "line",
                Some("y"),
                Some(15.0),
                None,
                None,
                None,
                Some("SLA"),
                Some("sla"),
            ),
            annotation(
                "line",
                Some("x"),
                None,
                None,
                Some("B"),
                None,
                Some("Focus"),
                None,
            ),
            annotation(
                "band",
                Some("y"),
                Some(5.0),
                Some(18.0),
                None,
                None,
                Some("zone"),
                None,
            ),
            annotation(
                "callout",
                None,
                None,
                None,
                Some("C"),
                Some(15.0),
                Some("Peak"),
                None,
            ),
        ];
        s
    };
    let theme = DefaultTheme;
    let data = bar_data();
    let raw = BarChart::render(&spec, &theme, &data).unwrap();
    let scene = build_scene(&spec, &theme, &data, raw);
    let ann = scene
        .output
        .layers
        .get_layer(LayerKind::Annotation)
        .expect("annotation layer");
    let texts: Vec<&str> = ann
        .commands
        .semantic
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Text { content, .. } => Some(content.as_str()),
            _ => None,
        })
        .collect();
    for expected in ["SLA", "Focus", "zone", "Peak"] {
        assert!(
            texts.contains(&expected),
            "missing annotation text {expected}: {texts:?}"
        );
    }
    let paths = ann
        .commands
        .semantic
        .iter()
        .filter(|c| matches!(c, DrawCmd::Path { .. }))
        .count();
    assert_eq!(paths, 2, "y waterline + x alignment line");
    assert_eq!(
        ann.commands
            .semantic
            .iter()
            .filter(|c| matches!(c, DrawCmd::Rect { .. }))
            .count(),
        1,
        "target band rect"
    );
    assert!(scene.part_regions.iter().any(|p| p.kind == "annotations"));

    let sla = scene
        .output
        .hit_regions
        .iter()
        .find(|h| {
            h.part.as_deref() == Some("annotation")
                && h.meta
                    .iter()
                    .any(|(k, v)| k == "annotation_id" && *v == FieldValue::Text("sla".into()))
        })
        .expect("waterline hit region carries annotation metadata");
    assert!(sla.bounds.width > 100.0);
    assert!(scene
        .output
        .hit_regions
        .iter()
        .any(|h| h.part.as_deref() == Some("annotation")
            && h.meta
                .iter()
                .any(|(k, v)| k == "annotation_kind" && *v == FieldValue::Text("callout".into()))));
}

#[test]
fn label_rules_filter_selective_value_labels() {
    let theme = DefaultTheme;
    let data = bar_data();
    let base_labels = ValueLabelsConfig {
        bubble: false,
        color: None,
        format: Some("{}".into()),
        font_size: None,
        padding: None,
        only: None,
    };
    let label_texts = |rules: Vec<LabelRule>| -> Vec<String> {
        let mut spec = bar_spec();
        spec.value_labels = Some(base_labels.clone());
        spec.label_rules = rules;
        let raw = BarChart::render(&spec, &theme, &data).unwrap();
        let scene = build_scene(&spec, &theme, &data, raw);
        scene
            .output
            .layers
            .get_layer(LayerKind::Annotation)
            .unwrap()
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Text { content, .. } => Some(content.clone()),
                _ => None,
            })
            .collect()
    };
    let rule = |mode: &str, count: Option<u32>, threshold: Option<f64>, operator: Option<&str>| {
        LabelRule {
            mode: mode.into(),
            count,
            field: None,
            position: Some("above".into()),
            format: None,
            threshold,
            operator: operator.map(str::to_string),
            color: None,
        }
    };
    assert_eq!(
        label_texts(vec![rule("max", None, None, None)]),
        vec!["20".to_string()],
        "max rule keeps only the peak label"
    );
    assert_eq!(
        label_texts(vec![rule("top", Some(2), None, None)]).len(),
        2,
        "top-N keeps N labels"
    );
    assert_eq!(
        label_texts(vec![rule("condition", None, Some(15.0), Some("gte"))]),
        vec!["20".to_string(), "15".to_string()],
        "condition keeps labels matching value predicate"
    );
    assert_eq!(
        label_texts(vec![rule("all", None, None, None)]).len(),
        3,
        "all keeps every label"
    );
}

#[test]
fn condition_rules_override_bar_and_line_colors() {
    let theme = DefaultTheme;
    let data = bar_data();
    let mut spec = bar_spec();
    spec.conditions = vec![
        ConditionRule {
            field: None,
            operator: "gte".into(),
            value: 15.0,
            value_to: None,
            color: Some("#00aa00".into()),
            opacity: None,
            series: None,
        },
        ConditionRule {
            field: None,
            operator: "lt".into(),
            value: 15.0,
            value_to: None,
            color: Some("#ff0000".into()),
            opacity: Some(0.5),
            series: None,
        },
    ];
    let out = BarChart::render(&spec, &theme, &data).unwrap();
    let fills: Vec<String> = out
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Rect {
                fill: Some(deneb_core::FillStyle::Color(c)),
                ..
            } => Some(c.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(fills.len(), 3);
    let low = deneb_core::color::Rgba::parse(&fills[0]).expect("rgba fill");
    assert!(
        low.r > 220 && low.g < 30 && (low.a - 0.5).abs() < 0.02,
        "{low:?}"
    );
    assert_eq!(fills[1], "#00aa00");
    assert_eq!(fills[2], "#00aa00");

    // Line chart splits strokes when conditions change color mid-series.
    let line_data = DataTable::with_columns(vec![
        Column::new(
            "x",
            DataType::Quantitative,
            vec![
                FieldValue::Numeric(1.0),
                FieldValue::Numeric(2.0),
                FieldValue::Numeric(3.0),
            ],
        ),
        Column::new(
            "y",
            DataType::Quantitative,
            vec![
                FieldValue::Numeric(5.0),
                FieldValue::Numeric(15.0),
                FieldValue::Numeric(25.0),
            ],
        ),
    ]);
    let mut line_spec = ChartSpec::builder()
        .mark(Mark::Line)
        .encoding(
            Encoding::new()
                .x(Field::quantitative("x"))
                .y(Field::quantitative("y")),
        )
        .width(400.0)
        .height(300.0)
        .build()
        .unwrap();
    line_spec.conditions = vec![ConditionRule {
        field: None,
        operator: "gte".into(),
        value: 15.0,
        value_to: None,
        color: Some("#ff0000".into()),
        opacity: None,
        series: None,
    }];
    let out = LineChart::render(&line_spec, &theme, &line_data).unwrap();
    let line_strokes: Vec<String> = out
        .layers
        .get_layer(LayerKind::Data)
        .unwrap()
        .commands
        .semantic
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Path {
                stroke: Some(StrokeStyle::WithWidth { color, .. }),
                ..
            } => Some(color.clone()),
            _ => None,
        })
        .collect();
    assert!(
        line_strokes.iter().any(|c| c == "#ff0000"),
        "condition-colored segment present: {line_strokes:?}"
    );
    assert!(
        line_strokes.iter().any(|c| c != "#ff0000"),
        "base-colored segment preserved: {line_strokes:?}"
    );
}

#[test]
fn heatmap_color_scale_classes_threshold_quantize_and_missing() {
    let theme = DefaultTheme;
    let heat_data = |values: Vec<Option<f64>>| {
        let labels = ["A", "B", "C", "D", "E"];
        DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Nominal,
                labels
                    .iter()
                    .map(|v| FieldValue::Text((*v).into()))
                    .collect(),
            ),
            Column::new(
                "y",
                DataType::Nominal,
                labels
                    .iter()
                    .map(|_| FieldValue::Text("R".into()))
                    .collect(),
            ),
            Column::new(
                "v",
                DataType::Quantitative,
                values
                    .into_iter()
                    .map(|v| v.map(FieldValue::Numeric).unwrap_or(FieldValue::Null))
                    .collect(),
            ),
        ])
    };
    let heat_spec = |scale: ColorScaleConfig| {
        let mut spec = ChartSpec::builder()
            .mark(Mark::Heatmap)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("x"))
                    .y(Field::nominal("y"))
                    .color(Field::quantitative("v")),
            )
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap();
        spec.color_scale = Some(scale);
        spec
    };
    let fills = |spec: &ChartSpec, data: &DataTable| -> Vec<String> {
        let out = HeatmapChart::render(spec, &theme, data).unwrap();
        out.layers
            .get_layer(LayerKind::Data)
            .unwrap()
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Rect {
                    fill: Some(deneb_core::FillStyle::Color(c)),
                    ..
                } => Some(c.to_lowercase()),
                _ => None,
            })
            .collect()
    };

    let threshold = ColorScaleConfig {
        kind: "threshold".into(),
        domain_min: None,
        domain_max: None,
        steps: None,
        thresholds: vec![25.0, 50.0, 75.0],
        colors: vec![
            "#111111".into(),
            "#222222".into(),
            "#333333".into(),
            "#444444".into(),
        ],
        missing_color: Some("#eeeeee".into()),
    };
    let data = heat_data(vec![Some(10.0), Some(30.0), Some(55.0), Some(80.0), None]);
    let got = fills(&heat_spec(threshold.clone()), &data);
    assert_eq!(
        got,
        vec![
            "#111111".to_string(),
            "#222222".to_string(),
            "#333333".to_string(),
            "#444444".to_string(),
            "#eeeeee".to_string()
        ],
        "threshold classes map to explicit colors and null to missingColor"
    );

    let quantize = ColorScaleConfig {
        kind: "quantize".into(),
        domain_min: Some(0.0),
        domain_max: Some(100.0),
        steps: Some(4),
        thresholds: Vec::new(),
        colors: vec![
            "#111111".into(),
            "#222222".into(),
            "#333333".into(),
            "#444444".into(),
        ],
        missing_color: None,
    };
    let data = heat_data(vec![Some(5.0), Some(25.0), Some(55.0), Some(95.0), None]);
    let got = fills(&heat_spec(quantize), &data);
    let mut distinct = got[..4].to_vec();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        4,
        "quantize yields four distinct bins: {got:?}"
    );
    assert_ne!(got[0], got[3], "low and high ends differ");
    assert_eq!(
        got[4].len(),
        7,
        "missing fallback color remains a solid color"
    );
}

#[test]
fn overlay_band_and_error_bar_layers_render_geometry() {
    let theme = DefaultTheme;
    let data = DataTable::with_columns(vec![
        Column::new(
            "x",
            DataType::Quantitative,
            vec![
                FieldValue::Numeric(1.0),
                FieldValue::Numeric(2.0),
                FieldValue::Numeric(3.0),
            ],
        ),
        Column::new(
            "y",
            DataType::Quantitative,
            vec![
                FieldValue::Numeric(10.0),
                FieldValue::Numeric(20.0),
                FieldValue::Numeric(15.0),
            ],
        ),
        Column::new(
            "low",
            DataType::Quantitative,
            vec![
                FieldValue::Numeric(8.0),
                FieldValue::Numeric(15.0),
                FieldValue::Numeric(10.0),
            ],
        ),
        Column::new(
            "high",
            DataType::Quantitative,
            vec![
                FieldValue::Numeric(12.0),
                FieldValue::Numeric(25.0),
                FieldValue::Numeric(20.0),
            ],
        ),
    ]);
    let base = ChartSpec::builder()
        .mark(Mark::Line)
        .encoding(
            Encoding::new()
                .x(Field::quantitative("x"))
                .y(Field::quantitative("y")),
        )
        .width(400.0)
        .height(300.0)
        .build()
        .unwrap();
    let layer = |band: bool, error_bar: bool| OverlayLayer {
        key: if band { "band" } else { "ci" }.into(),
        mark: if band { Mark::Area } else { Mark::Scatter },
        y_field: Some("low".into()),
        color_field: None,
        series_style: vec![{
            let mut style = deneb_component::SeriesStyle::color("*", "#3366cc");
            style.stroke_width = Some(2.0);
            style.fill_opacity = Some(0.25);
            style
        }],
        axis: None,
        value_labels: None,
        interpolate: None,
        tooltip_label: None,
        y_field_to: Some("high".into()),
        band,
        error_bar,
        label_rules: Vec::new(),
    };

    let band_out =
        render_band(&base, &layer(true, false), &theme, &data, Some((0.0, 30.0))).unwrap();
    let band_layer = band_out.layers.get_layer(LayerKind::Data).unwrap();
    assert_eq!(band_layer.commands.semantic.len(), 1, "single ribbon path");
    match &band_layer.commands.semantic[0] {
        DrawCmd::Path {
            segments,
            fill: Some(_),
            ..
        } => {
            assert!(matches!(segments[0], PathSegment::MoveTo(_, _)));
            assert_eq!(segments.len(), 7, "3 top + 3 bottom + close");
            assert!(matches!(segments[6], PathSegment::Close));
        }
        other => panic!("expected ribbon path, got {other:?}"),
    }
    assert_eq!(band_out.hit_regions.len(), 3);

    let err_out =
        render_error_bar(&base, &layer(false, true), &theme, &data, Some((0.0, 30.0))).unwrap();
    let err_layer = err_out.layers.get_layer(LayerKind::Data).unwrap();
    assert_eq!(
        err_layer.commands.semantic.len(),
        9,
        "3 rows × (whisker + 2 caps)"
    );
    assert_eq!(err_out.hit_regions.len(), 3);
    assert!(err_layer.commands.semantic.iter().all(|c| matches!(
        c,
        DrawCmd::Path {
            stroke: Some(StrokeStyle::WithWidth { .. }),
            ..
        }
    )));
    let _ = theme.default_stroke_width();
    let _ = theme.series_color(0);
}
