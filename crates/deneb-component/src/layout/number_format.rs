//! 刻度数值格式符 — d3-format 子集（v5 轴配置 number-format 面）
//!
//! 词表（与 `{}` 前后缀模板正交组合：标签 = 模板.replace("{}", 本格式符
//! 渲染值））：`[,]`（千分位分组）`[.N]`（小数位）`[~]`（去尾零）
//! `[f|s|%|d]`（类型，缺省 = 一般型）。语义对齐 d3-format：
//!
//! | 声明 | 15000 | 0.453 | 3.14159 |
//! |---|---|---|---|
//! | `,` / `,d` | `15,000` | `0` | `3` |
//! | `,.0f` | `15,000` | `0` | `3` |
//! | `,.2f` | `15,000.00` | `0.45` | `3.14` |
//! | `~s` | `15k` | `453m` | `3.14159` |
//! | `,` + 非整值走一般型 | — | `0.453` | `3.14159` |
//! | `.0%` | `1500000%` | `45%` | `314%` |
//!
//! 非法说明符返回 `None`（调用方回落缺省刻度渲染，不 panic）。

/// 解析格式说明符（闭文法：`,` × `.N` × `~` × 类型）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormatSpec {
    /// 千分位分组
    pub grouping: bool,
    /// 显式小数位（None = 缺省）
    pub precision: Option<usize>,
    /// 去尾零（仅显式小数位下有意义）
    pub trim: bool,
    /// 类型
    pub kind: FormatKind,
}

/// 格式类型闭集
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatKind {
    /// 一般型（缺省；有 `.N` 时按 f、否则显著位一般渲染）
    General,
    /// 定点小数
    Fixed,
    /// SI 缩写（k/M/G…）
    Si,
    /// 百分比（×100 + `%`）
    Percent,
    /// 整数（四舍五入取整）
    Integer,
}

/// 解析格式说明符；非法（含空串/未知字符/未知类型）返回 None。
pub fn parse_spec(input: &str) -> Option<FormatSpec> {
    if input.is_empty() {
        return None; // 空串非法——缺省语义 = 不声明 number-format
    }
    let mut chars = input.chars().peekable();
    let mut spec = FormatSpec {
        grouping: false,
        precision: None,
        trim: false,
        kind: FormatKind::General,
    };
    // `,`（d3 语法序：fill/align/sign/symbol 之后、宽度之后；子集只收分组旗标）
    if chars.peek() == Some(&',') {
        spec.grouping = true;
        chars.next();
    }
    // `.N` 精度
    if chars.peek() == Some(&'.') {
        chars.next();
        let mut digits = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_ascii_digit() {
                digits.push(c);
                chars.next();
            } else {
                break;
            }
        }
        if digits.is_empty() {
            return None;
        }
        spec.precision = Some(digits.parse::<usize>().ok()?);
    }
    // `~` 去尾零
    if chars.peek() == Some(&'~') {
        spec.trim = true;
        chars.next();
    }
    // 类型（可选）
    if let Some(&c) = chars.peek() {
        spec.kind = match c {
            'f' => FormatKind::Fixed,
            's' => FormatKind::Si,
            '%' => FormatKind::Percent,
            'd' => FormatKind::Integer,
            _ => return None,
        };
        chars.next();
    }
    if chars.next().is_some() {
        return None; // 词表外尾随字符
    }
    // 语义约束：d 与 % / s 不接受去尾零旗标外的组合歧义——d3 允许 `,.0%`、
    // `~s` 等,此处只禁已知非法组合（d + 精度）
    if spec.kind == FormatKind::Integer && spec.precision.is_some() {
        return None;
    }
    Some(spec)
}

/// 以说明符渲染数值。返回 None = 说明符非法（调用方回落缺省渲染）。
pub fn format_with_spec(value: f64, spec_input: &str) -> Option<String> {
    let spec = parse_spec(spec_input)?;
    Some(render(value, &spec))
}

/// 按已解析说明符渲染（测试与内部复用）。
pub fn render(value: f64, spec: &FormatSpec) -> String {
    match spec.kind {
        FormatKind::Fixed => {
            let precision = spec.precision.unwrap_or(6);
            let body = format!("{:.*}", precision, value);
            let body = if spec.trim { trim_zeros(&body) } else { body };
            group_if(&body, spec.grouping)
        }
        FormatKind::Integer => {
            let body = format!("{}", value.round() as i64);
            group_if(&body, spec.grouping)
        }
        FormatKind::Percent => {
            let scaled = value * 100.0;
            let precision = spec.precision.unwrap_or(0);
            let body = format!("{:.*}", precision, scaled);
            let body = if spec.trim { trim_zeros(&body) } else { body };
            format!("{}%", group_if(&body, spec.grouping))
        }
        FormatKind::Si => si_format(value, spec),
        FormatKind::General => {
            if let Some(precision) = spec.precision {
                // 带精度的 general 按 f 语义（d3：精度落在 f 上）
                let body = format!("{:.*}", precision, value);
                let body = if spec.trim { trim_zeros(&body) } else { body };
                group_if(&body, spec.grouping)
            } else {
                // 无精度 general：整数直出、小数走显著位一般渲染 + 可选分组
                if value.fract() == 0.0 && value.abs() < 1e15 {
                    group_if(&format!("{}", value as i64), spec.grouping)
                } else {
                    let body = crate::layout::TickCalculator::format_number(value);
                    group_if(&body, spec.grouping)
                }
            }
        }
    }
}

/// `s` 类型：按 SI 档缩放 + 词头（d3 语义： mantissa 保留 precision 位
/// 有效数字，`~` 去尾零）。
fn si_format(value: f64, spec: &FormatSpec) -> String {
    if !value.is_finite() {
        return format!("{}", value);
    }
    if value == 0.0 {
        return "0".to_string();
    }
    let (scale, prefix) = si_scale(value.abs());
    let mantissa = value / scale;
    // 有效数字：precision None = 缺省 3 位有效（图表刻度可读档）；
    // 显式 `.N` = 小数位；`~` 去尾零。
    let body = match spec.precision {
        Some(p) => {
            let b = format!("{:.*}", p, mantissa);
            if spec.trim {
                trim_zeros(&b)
            } else {
                b
            }
        }
        // 缺省 3 位小数定档 mantissa;`~` 去尾零(1500 → "1.50k" / ~ → "1.5k")
        None => {
            let b = format!("{:.2}", mantissa);
            if spec.trim {
                trim_zeros(&b)
            } else {
                b
            }
        }
    };
    format!("{}{}", group_if(&body, spec.grouping), prefix)
}

/// SI 档位单源（步进表自大向小首命中;禁散落手写档位副本）。
fn si_scale(abs: f64) -> (f64, &'static str) {
    const STEPS: [(f64, &str); 8] = [
        (1e9, "G"),
        (1e6, "M"),
        (1e3, "k"),
        (1.0, ""),
        (1e-3, "m"),
        (1e-6, "µ"),
        (1e-9, "n"),
        (1e-12, "p"),
    ];
    for (bound, prefix) in &STEPS {
        if abs >= *bound {
            return (*bound, prefix);
        }
    }
    (1.0, "")
}

/// 千分位分组（只处理整数部分,符号与小数部分原样保留）。
fn group_if(body: &str, grouping: bool) -> String {
    if !grouping {
        return body.to_string();
    }
    let (sign, rest) = match body.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", body),
    };
    let (int_part, frac_part) = match rest.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (rest, None),
    };
    let mut grouped = String::with_capacity(int_part.len() + int_part.len() / 3);
    let digits = int_part.as_bytes();
    for (i, &d) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(d as char);
    }
    match frac_part {
        Some(f) => format!("{}{}.{}", sign, grouped, f),
        None => format!("{}{}", sign, grouped),
    }
}

/// 去尾零（`1.50` → `1.5`;`1.00` → `1`;不动无小数点的形态）。
fn trim_zeros(body: &str) -> String {
    if !body.contains('.') {
        return body.to_string();
    }
    let trimmed = body.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(v: f64, spec: &str) -> Option<String> {
        format_with_spec(v, spec)
    }

    #[test]
    fn thousands_grouping() {
        assert_eq!(f(15000.0, ",").unwrap(), "15,000");
        assert_eq!(f(15000.0, ",d").unwrap(), "15,000");
        assert_eq!(f(14500.0, ",.0f").unwrap(), "14,500");
        assert_eq!(f(1234567.0, ",").unwrap(), "1,234,567");
        assert_eq!(f(-9876543.0, ",").unwrap(), "-9,876,543");
        assert_eq!(f(3333.3333, ",.2f").unwrap(), "3,333.33");
        assert_eq!(f(0.0, ",").unwrap(), "0");
        assert_eq!(f(999.0, ",").unwrap(), "999");
        // 无分组旗标不加逗号
        assert_eq!(f(15000.0, "d").unwrap(), "15000");
    }

    #[test]
    fn fixed_precision_and_trim() {
        assert_eq!(f(3.14159, ".2f").unwrap(), "3.14");
        assert_eq!(f(3.14159, ".4f").unwrap(), "3.1416");
        assert_eq!(f(2.0, ".2f").unwrap(), "2.00");
        assert_eq!(f(2.0, ".2~f").unwrap(), "2");
        assert_eq!(f(3.100, ".3~f").unwrap(), "3.1");
        // 缺省精度 = 6 位(d3 f 档)
        assert_eq!(f(3.14159265, "f").unwrap(), "3.141593");
        // 带精度的 general 与 f 同义
        assert_eq!(f(3.14159, ".2").unwrap(), "3.14");
    }

    #[test]
    fn si_abbreviation() {
        assert_eq!(f(15000.0, "~s").unwrap(), "15k");
        assert_eq!(f(1500000.0, "s").unwrap(), "1.50M");
        assert_eq!(f(1500000.0, "~s").unwrap(), "1.5M");
        assert_eq!(f(950.0, "~s").unwrap(), "950");
        assert_eq!(f(0.0, "~s").unwrap(), "0");
        assert_eq!(f(0.0015, "~s").unwrap(), "1.5m");
        assert_eq!(f(4_500_000_000.0, "~s").unwrap(), "4.5G");
        assert_eq!(f(15000.0, ",~s").unwrap(), "15k");
    }

    #[test]
    fn percent_and_integer() {
        assert_eq!(f(0.453, ".0%").unwrap(), "45%");
        assert_eq!(f(0.453, ".1%").unwrap(), "45.3%");
        // 裸 % 缺省 0 位小数(图表刻度惯例——d3 需显式 .0,本子集缺省即 0)
        assert_eq!(f(0.453, "%").unwrap(), "45%");
        assert_eq!(f(3.14159, "d").unwrap(), "3");
        assert_eq!(f(42.0, "d").unwrap(), "42");
        // d + 精度非法
        assert!(f(3.0, ".2d").is_none());
    }

    #[test]
    fn invalid_specs_rejected() {
        assert!(
            f(1.0, "").is_none(),
            "空串非法(缺省 = 不声明 number-format)"
        );
        assert!(f(1.0, "q").is_none());
        assert!(f(1.0, ".f").is_none());
        assert!(f(1.0, ",,f").is_none());
        assert!(f(1.0, ".2fx").is_none());
        assert!(f(1.0, "0.2f").is_none(), "宽度前缀不在子集");
    }

    #[test]
    fn negative_and_small() {
        assert_eq!(f(-14500.0, ",").unwrap(), "-14,500");
        assert_eq!(f(-0.5, ".1f").unwrap(), "-0.5");
        assert_eq!(f(0.001234, ",").unwrap(), "0.001234");
    }
}
