//! v6 预设默认值（WIT 层）— lieflat 代表家族的视觉配方。
//!
//! 预设只给形状 / 线条 / 密度 / 标注节奏与 parts 默认值；颜色仍由
//! theme.palette / 显式 palette 提供（token 纪律）。用户显式字段恒覆盖
//! 预设默认值。

use crate::wit_types::{
    WitAnimationConfig, WitAxisConfig, WitAxisStyle, WitChartParts, WitChartSpec, WitGridStyle,
    WitPartToggle, WitSeriesStyle, WitTooltipConfig, WitTooltipTrigger, WitValueLabelsConfig,
};

fn axis_style() -> WitAxisStyle {
    WitAxisStyle {
        show: None,
        position: None,
        format: None,
        max: None,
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
    }
}

fn merge_axis_config(spec: &mut WitChartSpec, edit: impl FnOnce(&mut WitAxisConfig)) {
    let mut cfg = spec.axis_config.take().unwrap_or(WitAxisConfig {
        x: None,
        y: None,
        grid: None,
    });
    edit(&mut cfg);
    spec.axis_config = Some(cfg);
}

fn set_axis_x_style(spec: &mut WitChartSpec, edit: impl FnOnce(&mut WitAxisStyle)) {
    merge_axis_config(spec, |cfg| {
        let mut x = cfg.x.take().unwrap_or_else(axis_style);
        edit(&mut x);
        cfg.x = Some(x);
    });
}

fn set_axis_y_style(spec: &mut WitChartSpec, edit: impl FnOnce(&mut WitAxisStyle)) {
    merge_axis_config(spec, |cfg| {
        let mut y = cfg.y.take().unwrap_or_else(axis_style);
        edit(&mut y);
        cfg.y = Some(y);
    });
}

fn set_grid(spec: &mut WitChartSpec, edit: impl FnOnce(&mut WitGridStyle)) {
    merge_axis_config(spec, |cfg| {
        let mut grid = cfg.grid.take().unwrap_or_default();
        edit(&mut grid);
        cfg.grid = Some(grid);
    });
}

fn ensure_value_labels(spec: &mut WitChartSpec) {
    if spec.value_labels.is_none() {
        spec.value_labels = Some(WitValueLabelsConfig {
            bubble: false,
            color: None,
            format: None,
            font_size: None,
            padding: None,
            only: None,
        });
    }
}

fn ensure_animation(spec: &mut WitChartSpec, stagger_ms: f64) {
    if spec.animation.is_none() {
        spec.animation = Some(WitAnimationConfig {
            enter_duration_ms: Some(900),
            stagger_ms: Some(stagger_ms),
            easing: Some("quartic-out".to_string()),
            disable: false,
        });
    }
}

fn ensure_tooltip(spec: &mut WitChartSpec, trigger: WitTooltipTrigger, share: bool) {
    if spec.tooltip.is_none() {
        spec.tooltip = Some(WitTooltipConfig {
            trigger,
            title: None,
            rows: Vec::new(),
            value_format: None,
            share,
            path: None,
        });
    }
}

/// 验证并应用 preset 默认值（显式字段覆盖 preset；未知名称返回 Err）。
pub fn apply_preset(spec: &mut WitChartSpec) -> Result<(), String> {
    let Some(raw) = spec.preset.clone() else {
        return Ok(());
    };
    let Some(name) = deneb_component::presets::canonical_preset(&raw) else {
        return Err(format!(
            "unknown preset `{raw}`; available: {}",
            deneb_component::presets::PRESET_NAMES.join(", ")
        ));
    };
    spec.preset = Some(name.to_string());
    let default_mark = match name {
        "rung-bars" | "tick-rows" | "dot-cascade" | "diverging-bar" => "bar",
        "rung-waterfall" => "waterfall",
        "tick-donut" | "hundred-field" | "tick-gauge" | "waffle" => "pie",
        "dumbbell" => "scatter",
        "matrix-heat" | "dot-heat" => "heatmap",
        "stream-ribbon" => "area",
        "jitter-strip" => "strip",
        _ => "bar",
    };
    if spec.mark.trim().is_empty() || spec.mark == "auto" {
        spec.mark = default_mark.to_string();
    }
    if spec.legend.is_none() {
        spec.legend = Some(matches!(name, "stream-ribbon" | "jitter-strip"));
    }
    if spec.bar_radius.is_none() {
        spec.bar_radius = Some(match name {
            "rung-bars" | "tick-rows" | "dot-cascade" => 8.0,
            "diverging-bar" => 4.0,
            _ => 3.0,
        });
    }
    if matches!(
        name,
        "tick-donut" | "hundred-field" | "tick-gauge" | "waffle"
    ) && spec.theta_field.is_none()
    {
        spec.theta_field = Some(spec.y_field.clone());
    }

    match name {
        "rung-bars" | "tick-rows" | "dot-cascade" | "diverging-bar" | "rung-waterfall"
        | "dumbbell" => {
            ensure_value_labels(spec);
            set_axis_x_style(spec, |x| {
                if x.title.is_none() {
                    x.title = Some(String::new());
                }
                if x.band_padding.is_none() {
                    x.band_padding = Some(match name {
                        "tick-rows" => 0.62,
                        "dot-cascade" => 0.68,
                        "rung-waterfall" => 0.5,
                        _ => 0.55,
                    });
                }
            });
            set_axis_y_style(spec, |y| {
                if y.show.is_none() {
                    y.show = Some(false);
                }
                if y.title.is_none() {
                    y.title = Some(String::new());
                }
            });
            set_grid(spec, |g| {
                if g.show.is_none() {
                    g.show = Some(false);
                }
            });
            ensure_animation(spec, 80.0);
        }
        "tick-donut" | "hundred-field" | "tick-gauge" | "waffle" => {
            set_axis_x_style(spec, |x| {
                if x.show.is_none() {
                    x.show = Some(false);
                }
            });
            set_axis_y_style(spec, |y| {
                if y.show.is_none() {
                    y.show = Some(false);
                }
            });
            set_grid(spec, |g| {
                if g.show.is_none() {
                    g.show = Some(false);
                }
            });
            ensure_tooltip(spec, WitTooltipTrigger::Item, true);
            ensure_animation(spec, 12.0);
        }
        "matrix-heat" | "dot-heat" => {
            set_grid(spec, |g| {
                if g.show.is_none() {
                    g.show = Some(false);
                }
            });
            ensure_animation(spec, 8.0);
        }
        "stream-ribbon" => {
            if spec.interpolate.is_none() {
                spec.interpolate = Some(crate::wit_types::WitInterpolateMethod::Monotone);
            }
            set_axis_y_style(spec, |y| {
                if y.show.is_none() {
                    y.show = Some(false);
                }
                if y.title.is_none() {
                    y.title = Some(String::new());
                }
            });
            set_grid(spec, |g| {
                if g.show.is_none() {
                    g.show = Some(false);
                }
            });
            ensure_tooltip(spec, WitTooltipTrigger::Axis, true);
            ensure_animation(spec, 12.0);
        }
        "jitter-strip" => {
            set_axis_y_style(spec, |y| {
                if y.show.is_none() {
                    y.show = Some(false);
                }
            });
            set_grid(spec, |g| {
                if g.show.is_none() {
                    g.show = Some(false);
                }
            });
            ensure_tooltip(spec, WitTooltipTrigger::Axis, false);
            ensure_animation(spec, 8.0);
        }
        _ => ensure_animation(spec, 12.0),
    }

    if matches!(name, "stream-ribbon" | "dumbbell") && spec.series_style.is_empty() {
        spec.series_style.push(WitSeriesStyle {
            field_value: "*".to_string(),
            color: None,
            stroke_width: Some(1.5),
            dash: None,
            pattern: None,
            fill_opacity: Some(if name == "stream-ribbon" { 0.5 } else { 1.0 }),
            pattern_cap: None,
            point: None,
            pattern_color: None,
            pattern_spacing: None,
            fill_gradient: None,
        });
    }

    if spec.parts.is_none() {
        spec.parts = Some(WitChartParts {
            axis_x: None,
            axis_y: None,
            grid: None,
            legend: None,
            title: Some(WitPartToggle { show: true }),
            annotations: Some(WitPartToggle { show: true }),
        });
    }
    ensure_tooltip(spec, WitTooltipTrigger::Item, false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_preset_lists_names() {
        let mut spec = WitChartSpec {
            preset: Some("not-a-preset".into()),
            ..Default::default()
        };
        let err = apply_preset(&mut spec).unwrap_err();
        assert!(err.contains("rung-bars"), "{err}");
    }

    #[test]
    fn preset_fills_default_mark_and_radius() {
        let mut spec = WitChartSpec {
            preset: Some("rung-bars".into()),
            x_field: "x".into(),
            y_field: "y".into(),
            ..Default::default()
        };
        apply_preset(&mut spec).unwrap();
        assert_eq!(spec.mark, "bar");
        assert_eq!(spec.bar_radius, Some(8.0));
        assert_eq!(spec.preset.as_deref(), Some("rung-bars"));
        let axis = spec.axis_config.expect("axis preset");
        assert_eq!(axis.y.and_then(|y| y.show), Some(false));
        assert_eq!(axis.grid.and_then(|g| g.show), Some(false));
        assert!(spec.animation.is_some());
    }

    #[test]
    fn explicit_fields_override_preset_defaults() {
        let mut spec = WitChartSpec {
            preset: Some("rung-bars".into()),
            mark: "line".into(),
            bar_radius: Some(20.0),
            animation: Some(WitAnimationConfig {
                enter_duration_ms: Some(200),
                stagger_ms: Some(0.0),
                easing: Some("linear".into()),
                disable: true,
            }),
            ..Default::default()
        };
        apply_preset(&mut spec).unwrap();
        assert_eq!(spec.mark, "line");
        assert_eq!(spec.bar_radius, Some(20.0));
        assert!(spec.animation.as_ref().unwrap().disable);
    }
}
