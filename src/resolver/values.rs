use std::collections::{BTreeMap, BTreeSet};

pub(super) type Variables = BTreeMap<String, String>;

/// The resolver currently supports literal numbers registered by `@property`.
#[derive(Default)]
pub(super) struct NumberProperties(BTreeMap<String, (bool, String)>);

impl NumberProperties {
    pub(super) fn from_graph(graph: &crate::SceneSourceGraph) -> Self {
        let mut properties = BTreeMap::new();
        for rule in &graph.css_rules {
            let Some(name) = rule
                .selectors
                .first()
                .and_then(|value| value.strip_prefix("@property "))
            else {
                continue;
            };
            let name = name.trim();
            let descriptor = |property: &str| {
                rule.declarations
                    .iter()
                    .rev()
                    .find(|decl| decl.property == property)
                    .map(|decl| decl.value.as_str())
            };
            let inherits = match descriptor("inherits") {
                Some("true") => true,
                Some("false") => false,
                _ => continue,
            };
            if name.starts_with("--")
                && matches!(descriptor("syntax"), Some(r#""<number>""# | "'<number>'"))
                && let Some(initial) = descriptor("initial-value").filter(|value| number(value))
            {
                properties.insert(name.to_owned(), (inherits, initial.to_owned()));
            }
        }
        Self(properties)
    }
}

fn number(value: &str) -> bool {
    value.trim().parse::<f64>().is_ok_and(f64::is_finite)
}

pub(super) fn cascade_variables(
    inherited: &Variables,
    local: &BTreeMap<&str, &str>,
    registered: &NumberProperties,
) -> Variables {
    let mut result = inherited.clone();
    for (name, (inherits, initial)) in &registered.0 {
        if !inherits || !result.contains_key(name) {
            result.insert(name.clone(), initial.clone());
        }
    }
    for &name in local.keys() {
        let value = VariableCascade {
            local,
            inherited,
            registered,
        }
        .compute(name, &mut Vec::new(), &mut BTreeSet::new());
        if let Some(value) = value {
            result.insert(name.to_owned(), value);
        } else {
            result.remove(name);
        }
    }
    result
}

struct VariableCascade<'a> {
    local: &'a BTreeMap<&'a str, &'a str>,
    inherited: &'a Variables,
    registered: &'a NumberProperties,
}

impl<'a> VariableCascade<'a> {
    fn compute(
        &self,
        name: &'a str,
        stack: &mut Vec<&'a str>,
        cycles: &mut BTreeSet<&'a str>,
    ) -> Option<String> {
        let registration = self.registered.0.get(name);
        let initial = || registration.map(|(_, value)| value.clone());
        let inherited = || self.inherited.get(name).cloned().or_else(initial);
        let unset = || match registration {
            Some((false, _)) => initial(),
            _ => inherited(),
        };
        match self.local.get(name).copied() {
            None | Some("unset") => unset(),
            Some("inherit") => inherited(),
            Some("initial") => initial(),
            Some(value) => {
                if let Some(index) = stack.iter().position(|entry| *entry == name) {
                    cycles.extend(stack[index..].iter().copied());
                    return None;
                }
                stack.push(name);
                let resolved = substitute_variables(value, &mut |dependency| {
                    if let Some((key, _)) = self.local.get_key_value(dependency) {
                        return self.compute(key, stack, cycles);
                    }
                    match self.registered.0.get(dependency) {
                        Some((false, initial)) => Some(initial.clone()),
                        registration => self
                            .inherited
                            .get(dependency)
                            .cloned()
                            .or_else(|| registration.map(|(_, initial)| initial.clone())),
                    }
                });
                stack.pop();
                if cycles.contains(name) {
                    initial()
                } else if registration.is_some() {
                    resolved.filter(|value| number(value)).or_else(unset)
                } else {
                    resolved
                }
            }
        }
    }
}

pub(super) fn substitute_variables(
    value: &str,
    lookup: &mut impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    let mut result = String::new();
    let mut rest = value;
    while let Some((index, _)) = unquoted(rest).find(|(index, token)| {
        *token == 'v'
            && rest[*index..].starts_with("var(")
            && rest[..*index]
                .chars()
                .next_back()
                .is_none_or(|ch| !ch.is_alphanumeric() && ch != '-' && ch != '_')
    }) {
        result.push_str(&rest[..index]);
        let argument = &rest[index + 4..];
        let end = tokens(argument).find_map(|(index, token)| (token == ')').then_some(index))?;
        let argument_list = &argument[..end];
        let comma =
            tokens(argument_list).find_map(|(index, token)| (token == ',').then_some(index));
        let name = argument_list[..comma.unwrap_or(argument_list.len())].trim();
        if !name.starts_with("--") {
            return None;
        }
        let replacement = lookup(name).or_else(|| {
            comma.and_then(|comma| substitute_variables(argument_list[comma + 1..].trim(), lookup))
        })?;
        result.push_str(&replacement);
        rest = &argument[end + 1..];
    }
    result.push_str(rest);
    Some(result)
}

/// Top-level characters, excluding quoted text and nested function arguments.
pub(crate) fn tokens(value: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut depth = 0usize;
    unquoted(value).filter(move |&(_, ch)| {
        if ch == '(' {
            depth += 1;
            return false;
        }
        if ch == ')' && depth > 0 {
            depth -= 1;
            return false;
        }
        depth == 0
    })
}

fn unquoted(value: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut quote = None;
    let mut escaped = false;
    value.char_indices().filter(move |&(_, ch)| {
        if escaped {
            escaped = false;
            return false;
        }
        if ch == '\\' {
            escaped = true;
            return false;
        }
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            }
            return false;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
            return false;
        }
        true
    })
}

pub(crate) fn value_parts(value: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    tokens(value)
        .filter(|(_, ch)| ch.is_ascii_whitespace())
        .map(|(index, _)| index)
        .chain(std::iter::once(value.len()))
        .filter_map(move |end| {
            let part = &value[start..end];
            start = end + 1;
            (!part.is_empty()).then_some(part)
        })
}

/// Parse a positive preferred width-to-height ratio.
pub(crate) fn parse_positive_ratio(value: &str) -> Option<f64> {
    let (width, height) = value.split_once('/').unwrap_or((value, "1"));
    let positive = |value: &str| {
        value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    Some(positive(width)? / positive(height)?)
}

/// Interpret the bounded CSS property as an optional preferred ratio.
pub(crate) fn parse_aspect_ratio(value: &str) -> Option<Option<f64>> {
    if value.trim().eq_ignore_ascii_case("auto") {
        return Some(None);
    }
    // A CSS number with a decimal point requires a digit immediately after it.
    if value
        .as_bytes()
        .windows(2)
        .any(|pair| pair[0] == b'.' && !pair[1].is_ascii_digit())
        || value.ends_with('.')
    {
        return None;
    }
    parse_positive_ratio(value)
        .filter(|ratio| ratio.is_finite() && *ratio > 0.0)
        .map(Some)
}

#[derive(Clone, Copy)]
pub(crate) struct LengthContext {
    pub em: f32,
    pub rem: f32,
    pub viewport: Option<(f32, f32)>,
    pub percent: Option<f32>,
}

impl Default for LengthContext {
    fn default() -> Self {
        Self {
            em: 16.0,
            rem: 16.0,
            viewport: None,
            percent: None,
        }
    }
}

#[derive(Clone, Copy)]
enum Quantity {
    Number(f32),
    Length(f32),
}

impl Quantity {
    fn magnitude(self) -> f32 {
        match self {
            Self::Number(value) | Self::Length(value) => value,
        }
    }

    fn map(self, f: impl FnOnce(f32) -> f32) -> Self {
        match self {
            Self::Number(value) => Self::Number(f(value)),
            Self::Length(value) => Self::Length(f(value)),
        }
    }

    fn same_unit(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    fn math(self, operator: char, rhs: Self) -> Option<Self> {
        match (operator, self, rhs) {
            ('+' | '-', left, right) if left.same_unit(right) => Some(left.map(|value| {
                if operator == '+' {
                    value + right.magnitude()
                } else {
                    value - right.magnitude()
                }
            })),
            ('*', Self::Number(left), right) => Some(right.map(|value| left * value)),
            ('*', left, Self::Number(right)) => Some(left.map(|value| value * right)),
            ('/', left, Self::Number(right)) if right != 0.0 => {
                Some(left.map(|value| value / right))
            }
            _ => None,
        }
    }
}

impl LengthContext {
    pub(crate) fn pixels(self, value: &str) -> Option<f32> {
        match self.quantity(value.trim())? {
            Quantity::Length(value) if value.is_finite() => Some(value),
            Quantity::Number(0.0) => Some(0.0),
            _ => None,
        }
    }

    fn quantity(self, value: &str) -> Option<Quantity> {
        if let Ok(number) = value.parse() {
            return Some(Quantity::Number(number));
        }
        for operators in [['+', '-'], ['*', '/']] {
            let operator = tokens(value)
                .filter(|&(index, ch)| {
                    operators.contains(&ch)
                        && index > 0
                        && (!matches!(ch, '+' | '-')
                            || (value.as_bytes()[index - 1].is_ascii_whitespace()
                                && value
                                    .as_bytes()
                                    .get(index + 1)
                                    .is_some_and(u8::is_ascii_whitespace)))
                })
                .last();
            if let Some((index, operator)) = operator {
                let left = self.quantity(value[..index].trim())?;
                let right = self.quantity(value[index + 1..].trim())?;
                return left.math(operator, right);
            }
        }
        if let Some(inner) = value
            .strip_prefix('(')
            .and_then(|input| input.strip_suffix(')'))
        {
            return self.quantity(inner.trim());
        }
        if let Some((name, inner)) = value.split_once('(') {
            let inner = inner.strip_suffix(')')?;
            return self.function(name, inner);
        }

        let unit = value[..].rfind(|ch: char| ch.is_ascii_digit() || ch == '.')? + 1;
        let (number, suffix) = value.split_at(unit);
        let number: f32 = number.parse().ok()?;
        let scale = match suffix {
            "px" => 1.0,
            "em" => self.em,
            "rem" => self.rem,
            "vw" | "svw" | "dvw" => self.viewport?.0 / 100.0,
            "vh" | "svh" | "dvh" => self.viewport?.1 / 100.0,
            "%" => self.percent? / 100.0,
            _ => return None,
        };
        Some(Quantity::Length(number * scale))
    }

    fn function(self, name: &str, inner: &str) -> Option<Quantity> {
        if name == "calc" {
            return self.quantity(inner.trim());
        }
        let mut start = 0;
        let quantities = tokens(inner)
            .filter(|(_, ch)| *ch == ',')
            .map(|(index, _)| index)
            .chain(std::iter::once(inner.len()))
            .map(|end| {
                let value = self.quantity(inner[start..end].trim());
                start = end + 1;
                value
            })
            .collect::<Option<Vec<_>>>()?;
        let first = *quantities.first()?;
        if !quantities.iter().all(|value| first.same_unit(*value)) {
            return None;
        }
        let result = match (name, quantities.as_slice()) {
            ("min", quantities) => quantities
                .iter()
                .map(|value| value.magnitude())
                .reduce(f32::min)?,
            ("max", quantities) => quantities
                .iter()
                .map(|value| value.magnitude())
                .reduce(f32::max)?,
            ("clamp", [min, value, max]) => {
                value.magnitude().min(max.magnitude()).max(min.magnitude())
            }
            _ => return None,
        };
        Some(first.map(|_| result))
    }
}
