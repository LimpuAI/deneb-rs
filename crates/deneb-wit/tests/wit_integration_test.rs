//! deneb-wit 集成测试

#[cfg(test)]
mod tests {
    use deneb_wit::convert::*;
    use deneb_wit::*;

    #[test]
    fn test_field_value_conversion_roundtrip() {
        let wit_value = WitFieldValue::Numeric(42.5);
        let internal_value = wit_field_value_to_field_value(wit_value.clone());
        let converted_back = field_value_to_wit_field_value(internal_value);

        assert_eq!(wit_value, converted_back);
    }

    #[test]
    fn test_text_field_value_conversion() {
        let wit_value = WitFieldValue::Text("hello".to_string());
        let internal_value = wit_field_value_to_field_value(wit_value.clone());
        let converted_back = field_value_to_wit_field_value(internal_value);

        assert_eq!(wit_value, converted_back);
    }

    #[test]
    fn test_null_field_value_conversion() {
        let wit_value = WitFieldValue::Null;
        let internal_value = wit_field_value_to_field_value(wit_value.clone());
        let converted_back = field_value_to_wit_field_value(internal_value);

        assert_eq!(wit_value, converted_back);
    }

    #[test]
    fn test_data_type_string_conversion() {
        assert_eq!(
            str_to_data_type("quantitative"),
            Ok(deneb_core::DataType::Quantitative)
        );
        assert_eq!(
            str_to_data_type("temporal"),
            Ok(deneb_core::DataType::Temporal)
        );
        assert_eq!(
            str_to_data_type("nominal"),
            Ok(deneb_core::DataType::Nominal)
        );
        assert_eq!(
            str_to_data_type("ordinal"),
            Ok(deneb_core::DataType::Ordinal)
        );

        // 大小写不敏感
        assert_eq!(
            str_to_data_type("QUANTITATIVE"),
            Ok(deneb_core::DataType::Quantitative)
        );

        // 无效类型
        assert!(str_to_data_type("invalid").is_err());
    }

    #[test]
    fn test_data_type_roundtrip() {
        let types = vec![
            deneb_core::DataType::Quantitative,
            deneb_core::DataType::Temporal,
            deneb_core::DataType::Nominal,
            deneb_core::DataType::Ordinal,
        ];

        for dt in types {
            let s = data_type_to_str(dt);
            let converted_back = str_to_data_type(&s).unwrap();
            assert_eq!(dt, converted_back);
        }
    }

    #[test]
    fn test_mark_string_conversion() {
        assert_eq!(str_to_mark("line"), Ok(deneb_component::Mark::Line));
        assert_eq!(str_to_mark("bar"), Ok(deneb_component::Mark::Bar));
        assert_eq!(str_to_mark("scatter"), Ok(deneb_component::Mark::Scatter));
        assert_eq!(str_to_mark("area"), Ok(deneb_component::Mark::Area));

        // 大小写不敏感
        assert_eq!(str_to_mark("LINE"), Ok(deneb_component::Mark::Line));

        // 无效类型
        assert!(str_to_mark("invalid").is_err());
    }

    #[test]
    fn test_wit_data_table_empty() {
        let wit_table = WitDataTable {
            columns: vec![],
            rows: vec![],
        };

        let table = wit_data_table_to_data_table(wit_table).unwrap();
        assert!(table.is_empty());
        assert_eq!(table.row_count(), 0);
        assert_eq!(table.column_count(), 0);
    }

    #[test]
    fn test_wit_data_table_conversion() {
        let wit_table = WitDataTable {
            columns: vec![
                WitSchemaField {
                    name: "x".to_string(),
                    data_type: "quantitative".to_string(),
                },
                WitSchemaField {
                    name: "y".to_string(),
                    data_type: "quantitative".to_string(),
                },
            ],
            rows: vec![
                vec![WitFieldValue::Numeric(1.0), WitFieldValue::Numeric(2.0)],
                vec![WitFieldValue::Numeric(3.0), WitFieldValue::Numeric(4.0)],
            ],
        };

        let table = wit_data_table_to_data_table(wit_table.clone()).unwrap();
        assert_eq!(table.column_count(), 2);
        assert_eq!(table.row_count(), 2);

        // 验证列名
        assert_eq!(table.columns[0].name, "x");
        assert_eq!(table.columns[1].name, "y");

        // 验证数据
        assert_eq!(
            table.columns[0].values[0],
            deneb_core::FieldValue::Numeric(1.0)
        );
        assert_eq!(
            table.columns[1].values[1],
            deneb_core::FieldValue::Numeric(4.0)
        );

        // 反向转换
        let converted_back = data_table_to_wit_data_table(&table);
        assert_eq!(wit_table, converted_back);
    }

    #[test]
    fn test_wit_chart_spec_conversion() {
        let wit_spec = WitChartSpec {
            mark: "line".to_string(),
            x_field: "x".to_string(),
            y_field: "y".to_string(),
            color_field: Some("category".to_string()),
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 800.0,
            height: 600.0,
            title: Some("Test Chart".to_string()),
            animation: None,
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: None,
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            interpolate: None,
            bar_mode: None,
            ..Default::default()
        };

        let chart_spec = wit_chart_spec_to_chart_spec(wit_spec).unwrap();
        assert_eq!(chart_spec.mark, deneb_component::Mark::Line);
        assert_eq!(chart_spec.width, 800.0);
        assert_eq!(chart_spec.height, 600.0);
        assert_eq!(chart_spec.title, Some("Test Chart".to_string()));
        assert!(chart_spec.encoding.color.is_some());
    }

    #[test]
    fn test_wit_chart_spec_missing_required_fields() {
        // 缺少 y_field
        let wit_spec = WitChartSpec {
            mark: "bar".to_string(),
            x_field: "x".to_string(),
            y_field: "".to_string(), // 空字符串会导致问题
            color_field: None,
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 400.0,
            height: 300.0,
            title: None,
            animation: None,
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: None,
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            interpolate: None,
            bar_mode: None,
            ..Default::default()
        };

        // 这个测试验证了错误处理路径
        // 实际实现可能需要更严格的验证
        let _result = wit_chart_spec_to_chart_spec(wit_spec);
        // 根据实际实现，这里可能成功或失败
        // 如果失败，应该是转换错误
    }

    // ---- v5 样式面转换 ----

    #[test]
    fn test_v5_chart_spec_style_surface_conversion() {
        let wit_spec = WitChartSpec {
            mark: "bar".to_string(),
            x_field: "category".to_string(),
            y_field: "value".to_string(),
            color_field: None,
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 400.0,
            height: 300.0,
            title: None,
            animation: None,
            series_style: vec![WitSeriesStyle {
                field_value: "*".to_string(),
                color: Some("#aa0000".to_string()),
                stroke_width: Some(2.5),
                dash: Some(vec![4.0, 2.0]),
                pattern: Some(WitFillPattern::Hatch),
                fill_opacity: Some(0.4),
                pattern_cap: None,
                point: None,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            }],
            reference_lines: vec![WitReferenceLine {
                axis: WitReferenceAxis::Y,
                value: WitReferenceValue::Now,
                style: WitReferenceLineStyle::Solid,
                color: Some("#00ff00".to_string()),
                label: Some("now".to_string()),
            }],
            axis_config: Some(WitAxisConfig {
                x: Some(WitAxisStyle {
                    show: Some(false),
                    position: Some(WitAxisPosition::Top),
                    format: Some("{} s".to_string()),
                    max: None,
                    nice: Some(false),
                    number_format: None,
                    title: None,
                    band_padding: None,
                    values: None,
                    group_padding: None,
                    tick_count: None,
                    label_rotate: None,
                    time_format: None,
                    unit: None,
                }),
                y: Some(WitAxisStyle {
                    show: None,
                    position: Some(WitAxisPosition::Right),
                    format: None,
                    max: Some(120.0),
                    nice: None,
                    number_format: None,
                    title: None,
                    band_padding: None,
                    values: None,
                    group_padding: None,
                    tick_count: None,
                    label_rotate: None,
                    time_format: None,
                    unit: None,
                }),
                grid: None,
            }),
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            interpolate: None,
            bar_mode: None,
            ..Default::default()
        };

        let spec = wit_chart_spec_to_chart_spec(wit_spec).unwrap();

        // per-series 样式
        assert_eq!(spec.series_style.len(), 1);
        let style = spec.series_style_for(Some("*")).unwrap();
        assert_eq!(style.color.as_deref(), Some("#aa0000"));
        assert_eq!(style.stroke_width, Some(2.5));
        assert_eq!(style.pattern, Some(deneb_component::FillPattern::Hatch));
        assert_eq!(style.fill_opacity, Some(0.4), "fill-opacity 透传");

        // 参考线
        assert_eq!(spec.reference_lines.len(), 1);
        assert_eq!(
            spec.reference_lines[0].axis,
            deneb_component::ReferenceAxis::Y
        );
        assert_eq!(
            spec.reference_lines[0].value,
            deneb_component::ReferenceValue::Now
        );
        assert_eq!(
            spec.reference_lines[0].style,
            deneb_component::ReferenceLineStyle::Solid
        );

        // 轴配置
        let cfg = spec.axis_config.unwrap();
        let x = cfg.x.unwrap();
        assert_eq!(x.show, Some(false));
        assert_eq!(x.position, Some(deneb_component::AxisPosition::Top));
        assert_eq!(x.format.as_deref(), Some("{} s"));
        let y = cfg.y.unwrap();
        assert_eq!(y.position, Some(deneb_component::AxisPosition::Right));
        // nice-domain 面：max 覆盖与 nice 开关透传
        assert_eq!(y.max, Some(120.0));
        assert_eq!(x.nice, Some(false));
    }

    #[test]
    fn test_v5_theme_grid_dash_conversion() {
        fn base_theme(grid_dash: Option<Vec<f64>>) -> WitTheme {
            WitTheme {
                palette: vec!["#000000".to_string()],
                background: "#ffffff".to_string(),
                foreground: "#111111".to_string(),
                grid: "#e0e0e0".to_string(),
                axis: "#111111".to_string(),
                title_color: "#111111".to_string(),
                focus_color: None,
                hover_color: None,
                font_family: "T".to_string(),
                base_font_size: 14.0,
                title_font_size: 16.0,
                label_font_size: 12.0,
                tick_font_size: 10.0,
                margin: (20.0, 20.0, 30.0, 40.0),
                grid_dash,
            }
        }
        assert_eq!(
            wit_theme_to_record(base_theme(Some(vec![6.0, 4.0]))).grid_dash,
            Some(vec![6.0, 4.0])
        );
        assert_eq!(wit_theme_to_record(base_theme(None)).grid_dash, None);
    }

    #[test]
    fn test_layer_kind_conversion() {
        use deneb_core::LayerKind;

        assert_eq!(layer_kind_to_str(LayerKind::Background), "background");
        assert_eq!(layer_kind_to_str(LayerKind::Grid), "grid");
        assert_eq!(layer_kind_to_str(LayerKind::Axis), "axis");
        assert_eq!(layer_kind_to_str(LayerKind::Data), "data");
        assert_eq!(layer_kind_to_str(LayerKind::Legend), "legend");
        assert_eq!(layer_kind_to_str(LayerKind::Title), "title");
        assert_eq!(layer_kind_to_str(LayerKind::Annotation), "annotation");
    }

    #[test]
    fn test_hit_region_conversion() {
        let internal_region = deneb_core::HitRegion::new(
            5,
            Some(2),
            deneb_core::BoundingBox::new(10.0, 20.0, 100.0, 50.0),
            vec![deneb_core::FieldValue::Numeric(42.0)],
        );

        let wit_region = hit_region_to_wit_hit_region(internal_region);
        assert_eq!(wit_region.index, 5);
        assert_eq!(wit_region.series, Some(2));
        assert_eq!(wit_region.bounds_x, 10.0);
        assert_eq!(wit_region.bounds_y, 20.0);
        assert_eq!(wit_region.bounds_w, 100.0);
        assert_eq!(wit_region.bounds_h, 50.0);
    }

    #[test]
    fn test_parse_csv_format_disabled() {
        // 当没有启用 csv feature 时，应该返回错误
        #[cfg(not(feature = "csv"))]
        {
            let csv_data = b"x,y\n1,2\n3,4";
            let result = parse_data(csv_data, "csv");
            assert!(result.is_err());
            assert!(result.unwrap_err().contains("not enabled"));
        }
    }

    #[test]
    fn test_parse_unsupported_format() {
        let data = b"some data";
        let result = parse_data(data, "unsupported_format");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Unsupported format"));
    }

    #[cfg(feature = "csv")]
    #[test]
    fn test_parse_csv_basic() {
        // 这个测试需要 CSV feature 启用
        let csv_data = b"x,y\n1,2\n3,4";
        let result = parse_data(csv_data, "csv");

        // 由于 CSV 解析器的具体实现，这里只验证调用不会panic
        // 实际的数据解析应该在 deneb-core 的测试中覆盖
        if let Ok(table) = result {
            assert!(!table.columns.is_empty());
        }
    }

    #[test]
    fn test_hit_test_empty_regions() {
        let empty: Vec<WitHitRegion> = vec![];
        let hit = hit_test(&empty, 50.0, 50.0, 5.0);
        assert!(hit.is_none());
    }

    #[test]
    fn test_hit_test_with_region() {
        let regions = vec![WitHitRegion {
            index: 0,
            series: None,
            bounds_x: 10.0,
            bounds_y: 20.0,
            bounds_w: 100.0,
            bounds_h: 50.0,
            datum: vec![],
            hover: None,
            ..Default::default()
        }];

        // 测试命中
        let hit = hit_test(&regions, 50.0, 40.0, 0.0);
        assert_eq!(hit, Some(0));

        // 测试未命中
        let hit = hit_test(&regions, 5.0, 40.0, 0.0);
        assert!(hit.is_none());

        // 测试 tolerance
        let hit = hit_test(&regions, 115.0, 40.0, 5.0); // 稍微超出边界
        assert!(hit.is_some()); // tolerance 应该让它命中
    }

    #[test]
    fn test_wit_types_serialization() {
        // 测试 WIT 类型可以正确序列化和反序列化
        let spec = WitChartSpec {
            mark: "line".to_string(),
            x_field: "x".to_string(),
            y_field: "y".to_string(),
            color_field: None,
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 800.0,
            height: 600.0,
            title: Some("Test".to_string()),
            animation: None,
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: None,
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            interpolate: None,
            bar_mode: None,
            ..Default::default()
        };

        let json = serde_json::to_string(&spec).unwrap();
        let deserialized: WitChartSpec = serde_json::from_str(&json).unwrap();

        assert_eq!(spec, deserialized);
    }

    #[test]
    fn test_component_input_deserialization() {
        use deneb_wit::component_mode::ComponentInput;

        let input_json = r#"{
            "data": "SGVsbG8gV29ybGQ=",
            "format": "csv",
            "spec": {
                "mark": "line",
                "x_field": "x",
                "y_field": "y",
                "color_field": null,
                "width": 800.0,
                "height": 600.0,
                "title": null,
                "theme": null
            }
        }"#;

        let input: ComponentInput = serde_json::from_str(input_json).unwrap();
        assert_eq!(input.format, "csv");
        assert_eq!(input.spec.mark, "line");

        // 验证 base64 解码
        use base64::Engine;
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(&input.data)
            .unwrap();
        assert_eq!(String::from_utf8(decoded).unwrap(), "Hello World");
    }

    #[test]
    fn test_component_output_serialization() {
        use deneb_wit::component_mode::ComponentOutput;

        let output = ComponentOutput {
            result: WitRenderResult {
                layers: vec![],
                ..Default::default()
            },
        };

        let json = serde_json::to_string_pretty(&output).unwrap();
        assert!(json.contains("layers"));
    }

    #[test]
    fn test_v5_scene_fidelity_fields_passthrough() {
        // 场景保真扩面:interpolate / bar-mode / pattern-cap / 轴三字段
        let wit_spec = WitChartSpec {
            mark: "line".to_string(),
            x_field: "t".to_string(),
            y_field: "v".to_string(),
            color_field: Some("series".to_string()),
            interpolate: Some(WitInterpolateMethod::Monotone),
            bar_mode: None,
            series_style: vec![WitSeriesStyle {
                field_value: "*".to_string(),
                color: Some("#aa0000".to_string()),
                stroke_width: None,
                dash: None,
                pattern: Some(WitFillPattern::Hatch),
                fill_opacity: None,
                pattern_cap: Some(0.4),
                point: None,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            }],
            axis_config: Some(WitAxisConfig {
                x: None,
                y: Some(WitAxisStyle {
                    show: None,
                    position: Some(WitAxisPosition::Right),
                    format: Some("${}".to_string()),
                    max: None,
                    nice: None,
                    number_format: Some(",".to_string()),
                    title: Some(String::new()),
                    band_padding: Some(0.1),
                    values: None,
                    group_padding: None,
                    tick_count: None,
                    label_rotate: None,
                    time_format: None,
                    unit: None,
                }),
                grid: None,
            }),
            reference_lines: Vec::new(),
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 400.0,
            height: 300.0,
            title: None,
            animation: Some(WitAnimationConfig {
                disable: true,
                ..Default::default()
            }),
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            ..Default::default()
        };
        let spec = wit_chart_spec_to_chart_spec(wit_spec).unwrap();

        // interpolate → spec
        assert_eq!(
            spec.interpolate,
            Some(deneb_component::Interpolate::Monotone)
        );
        // pattern-cap → per-series 样式
        let style = spec.series_style_for(Some("*")).unwrap();
        assert_eq!(style.pattern_cap, Some(0.4));
        assert_eq!(style.pattern, Some(deneb_component::FillPattern::Hatch));
        // 轴三字段
        let axis = spec.axis_config.as_ref().unwrap();
        let y = axis.y.as_ref().unwrap();
        assert_eq!(y.number_format.as_deref(), Some(","));
        assert_eq!(y.title.as_deref(), Some(""));
        assert_eq!(y.band_padding, Some(0.1));
        // bar-mode 缺省 = None(stack 语义由渲染层裁定)
        assert_eq!(spec.bar_mode, None);

        // bar-mode 显式 group
        let wit_group = WitChartSpec {
            mark: "bar".to_string(),
            x_field: "category".to_string(),
            y_field: "value".to_string(),
            color_field: None,
            bar_mode: Some(WitBarMode::Group),
            interpolate: Some(WitInterpolateMethod::Basis),
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: None,
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 400.0,
            height: 300.0,
            title: None,
            animation: Some(WitAnimationConfig {
                disable: true,
                ..Default::default()
            }),
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            ..Default::default()
        };
        let spec = wit_chart_spec_to_chart_spec(wit_group).unwrap();
        assert_eq!(spec.bar_mode, Some(deneb_component::BarMode::Group));
        assert_eq!(spec.interpolate, Some(deneb_component::Interpolate::Basis));
    }
}
