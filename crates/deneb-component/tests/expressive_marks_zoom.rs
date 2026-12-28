//! 特殊标记 / dataZoom / 面积渐变渲染测试。

use deneb_component::scene::build_scene;
use deneb_component::spec::{
    ChartSpec, DataZoomAxis, DataZoomConfig, Encoding, Field, FillGradient, Mark, MarkLabelConfig,
    MarkLine, MarkPoint, SeriesStyle,
};
use deneb_component::theme::DefaultTheme;
use deneb_component::{AreaChart, BarChart};
use deneb_core::{
    Column, DataTable, DataType, DrawCmd, FieldValue, FillStyle, GradientKind, GradientStop,
    LayerKind,
};

fn line_data() -> DataTable {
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

#[test]
fn mark_points_and_lines_render_aggregates_custom_labels_and_hits() {
    let mut spec = bar_spec();
    spec.title = Some("Marks".into());
    spec.mark_points = vec![
        MarkPoint {
            id: Some("hi".into()),
            kind: "max".into(),
            symbol: Some("pin".into()),
            label: Some(MarkLabelConfig {
                text: Some("High {value}".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        MarkPoint {
            id: Some("lo".into()),
            kind: "min".into(),
            symbol: Some("circle".into()),
            label: Some(MarkLabelConfig {
                text: Some("{value}".into()),
                format: Some(".1f".into()),
                position: Some("top".into()),
                background: Some("#ffcc00".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        MarkPoint {
            id: Some("custom".into()),
            kind: "value".into(),
            value: Some(12.0),
            category: Some("B".into()),
            symbol: Some("diamond".into()),
            ..Default::default()
        },
    ];
    spec.mark_lines = vec![MarkLine {
        id: Some("avg".into()),
        kind: "avg".into(),
        start_dot: true,
        end_arrow: true,
        label_position: Some("end".into()),
        label: Some(MarkLabelConfig {
            text: Some("avg {value}".into()),
            format: Some(".1f".into()),
            ..Default::default()
        }),
        ..Default::default()
    }];
    let theme = DefaultTheme;
    let data = line_data();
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
    assert!(texts.contains(&"High 20"), "max pin label: {texts:?}");
    assert!(texts.contains(&"10.0"), "min circle label: {texts:?}");
    assert!(texts.contains(&"avg 15.0"), "avg line label: {texts:?}");

    let points: Vec<_> = scene
        .output
        .hit_regions
        .iter()
        .filter(|h| h.part.as_deref() == Some("mark_point"))
        .collect();
    assert_eq!(points.len(), 3, "three mark points with hit regions");
    let hi = points
        .iter()
        .find(|h| {
            h.meta
                .iter()
                .any(|(k, v)| k == "mark_id" && *v == FieldValue::Text("hi".into()))
        })
        .expect("hi hit");
    assert!(hi
        .meta
        .iter()
        .any(|(k, v)| k == "mark_kind" && *v == FieldValue::Text("max".into())));
    assert!(hi
        .meta
        .iter()
        .any(|(k, v)| k == "value" && *v == FieldValue::Numeric(20.0)));
    assert!(points.iter().any(|h| h
        .meta
        .iter()
        .any(|(k, v)| k == "value" && *v == FieldValue::Numeric(12.0))));

    let line_hits: Vec<_> = scene
        .output
        .hit_regions
        .iter()
        .filter(|h| h.part.as_deref() == Some("mark_line"))
        .collect();
    assert_eq!(line_hits.len(), 1);
    assert!(line_hits[0]
        .meta
        .iter()
        .any(|(k, v)| k == "value" && *v == FieldValue::Numeric(15.0)));
}

#[test]
fn data_zoom_renders_x_and_y_sliders_with_geometry_and_hit_roles() {
    let mut spec = bar_spec();
    spec.data_zoom = vec![
        DataZoomConfig {
            axis: DataZoomAxis::X,
            show: true,
            start: 0.2,
            end: 0.8,
            size: Some(44.0),
            mini_chart: Some(true),
            color: Some("#3366cc".into()),
            background: Some("#f2f4f7".into()),
        },
        DataZoomConfig {
            axis: DataZoomAxis::Y,
            show: true,
            start: 0.1,
            end: 0.9,
            size: Some(30.0),
            mini_chart: Some(true),
            color: Some("#3366cc".into()),
            background: None,
        },
    ];
    let theme = DefaultTheme;
    let data = line_data();
    let raw = BarChart::render(&spec, &theme, &data).unwrap();
    let scene = build_scene(&spec, &theme, &data, raw);
    let ann = scene
        .output
        .layers
        .get_layer(LayerKind::Annotation)
        .expect("annotation layer");
    assert!(ann
        .commands
        .semantic
        .iter()
        .any(|c| matches!(c, DrawCmd::Rect { .. })));
    let dz_hits: Vec<_> = scene
        .output
        .hit_regions
        .iter()
        .filter(|h| h.part.as_deref() == Some("datazoom"))
        .collect();
    assert_eq!(dz_hits.len(), 8, "4 hit roles per axis");
    for axis in ["x", "y"] {
        for role in ["start", "end", "window", "track"] {
            assert!(
                dz_hits.iter().any(|h| {
                    h.meta
                        .iter()
                        .any(|(k, v)| k == "axis" && *v == FieldValue::Text(axis.into()))
                        && h.meta
                            .iter()
                            .any(|(k, v)| k == "role" && *v == FieldValue::Text(role.into()))
                }),
                "missing datazoom {axis}/{role}"
            );
        }
    }
    // 滑块占位压缩绘图区
    assert!(
        scene.plot_area.height < 240.0,
        "x dataZoom reserves bottom space"
    );
    assert!(
        scene.plot_area.width < 330.0,
        "y dataZoom reserves right space"
    );
}

#[test]
fn area_fill_gradient_uses_declared_stops_and_direction() {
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
                FieldValue::Numeric(2.0),
                FieldValue::Numeric(6.0),
                FieldValue::Numeric(4.0),
            ],
        ),
    ]);
    let make_spec = |horizontal: bool| {
        let mut style = SeriesStyle::color("*", "#ff5500");
        style.fill_gradient = Some(FillGradient {
            horizontal,
            stops: vec![
                GradientStop::new(0.0, "#ff5500"),
                GradientStop::new(1.0, "#0055ff"),
            ],
        });
        ChartSpec::builder()
            .mark(Mark::Area)
            .encoding(
                Encoding::new()
                    .x(Field::quantitative("x"))
                    .y(Field::quantitative("y")),
            )
            .width(400.0)
            .height(300.0)
            .with_series_style(style)
            .build()
            .unwrap()
    };
    let theme = DefaultTheme;
    for horizontal in [false, true] {
        let spec = make_spec(horizontal);
        let out = AreaChart::render(&spec, &theme, &data).unwrap();
        let cmd = out
            .layers
            .get_layer(LayerKind::Data)
            .unwrap()
            .commands
            .semantic
            .iter()
            .find(|c| {
                matches!(
                    c,
                    DrawCmd::Path {
                        fill: Some(FillStyle::Gradient(_)),
                        ..
                    }
                )
            })
            .expect("gradient area fill");
        match cmd {
            DrawCmd::Path {
                fill: Some(FillStyle::Gradient(g)),
                ..
            } => {
                assert_eq!(g.stops.len(), 2);
                assert_eq!(g.stops[0].color, "#ff5500");
                assert_eq!(g.stops[1].color, "#0055ff");
                match g.kind {
                    GradientKind::Linear { x0, x1, .. } => {
                        assert_eq!(x1 > x0, horizontal, "horizontal direction controls x span");
                    }
                    _ => panic!("expected linear gradient"),
                }
            }
            _ => unreachable!(),
        }
    }
}
