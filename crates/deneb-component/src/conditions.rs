//! 条件样式求值 — 按数据值/系列谓词返回颜色/透明度覆盖。

use crate::spec::ChartSpec;
use deneb_core::DataTable;

fn matches(left: f64, operator: &str, value: f64, value_to: Option<f64>) -> bool {
    match operator {
        "gte" => left >= value,
        "lt" => left < value,
        "lte" => left <= value,
        "eq" => (left - value).abs() < 1e-9,
        "ne" => (left - value).abs() >= 1e-9,
        "between" => left >= value && value_to.is_some_and(|hi| left <= hi),
        _ => left > value,
    }
}

/// 命中第一条条件规则时的覆盖 `(color, opacity)`。
pub fn condition_override(
    spec: &ChartSpec,
    data: &DataTable,
    row_idx: usize,
    series_key: Option<&str>,
    y_value: Option<f64>,
) -> Option<(Option<String>, Option<f64>)> {
    if spec.conditions.is_empty() {
        return None;
    }
    for rule in &spec.conditions {
        if let Some(series) = rule.series.as_deref() {
            if series != "*" && series_key != Some(series) {
                continue;
            }
        }
        let left = if let Some(field) = rule.field.as_deref() {
            data.get_column(field)
                .and_then(|c| c.get(row_idx))
                .and_then(|v| {
                    v.as_numeric()
                        .or_else(|| v.as_text().and_then(|s| s.trim().parse::<f64>().ok()))
                })
        } else if let Some(y) = y_value {
            Some(y)
        } else {
            spec.encoding
                .y
                .as_ref()
                .and_then(|f| data.get_column(&f.name))
                .and_then(|c| c.get(row_idx))
                .and_then(|v| v.as_numeric())
        };
        let Some(left) = left.filter(|v| v.is_finite()) else {
            continue;
        };
        if matches(left, &rule.operator, rule.value, rule.value_to) {
            return Some((rule.color.clone(), rule.opacity));
        }
    }
    None
}
