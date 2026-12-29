use crate::controls::{DEAD_ZONE, dead_zone};

/// A processor or interaction with its parameters, for example `Hold(duration=0.4)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parameterized {
    pub name: String,
    pub parameters: Vec<(String, f32)>,
}

impl Parameterized {
    /// Reads a list separated by `;`. Truth values are 0 and 1.
    pub fn parse_list(text: &str) -> Vec<Self> {
        // Parameters are separated by commas, so this does not cut them apart.
        let items = text.split(';').map(str::trim);
        items
            .filter(|item| !item.is_empty())
            .map(|item| {
                let (name, parameters) = item.split_once('(').unwrap_or((item, ""));
                let parameters = parameters.trim_end_matches(')').split(',');
                Self {
                    name: name.trim().to_owned(),
                    parameters: parameters
                        .filter_map(|parameter| {
                            let (name, value) = parameter.split_once('=')?;
                            let value = match value.trim() {
                                "true" => 1.0,
                                "false" => 0.0,
                                number => number.parse().ok()?,
                            };
                            Some((name.trim().to_owned(), value))
                        })
                        .collect(),
                }
            })
            .collect()
    }

    pub fn write_list(items: &[Self]) -> String {
        let write = |item: &Self| {
            if item.parameters.is_empty() {
                return item.name.clone();
            }
            let parameters: Vec<_> = item
                .parameters
                .iter()
                .map(|(name, value)| {
                    let template = find_template(&item.name);
                    let is_switch = template.is_some_and(|t| t.switches.contains(&name.as_str()));
                    if is_switch {
                        format!("{name}={}", *value != 0.0)
                    } else {
                        format!("{name}={value}")
                    }
                })
                .collect();
            format!("{}({})", item.name, parameters.join(","))
        };
        items.iter().map(write).collect::<Vec<_>>().join(";")
    }

    pub fn get(&self, name: &str) -> Option<f32> {
        let mut parameters = self.parameters.iter();
        let (_, value) = parameters.find(|(own, _)| own.eq_ignore_ascii_case(name))?;
        Some(*value)
    }

    fn get_or(&self, name: &str, default: f32) -> f32 {
        self.get(name).unwrap_or(default)
    }
}

/// A kind of processor or interaction that the user can add.
#[derive(Debug)]
pub struct Template {
    pub name: &'static str,
    pub label: &'static str,
    /// With their default values.
    pub parameters: &'static [(&'static str, f32)],
    /// Parameters that are true or false.
    pub switches: &'static [&'static str],
    /// Whether it works with directions, numbers or both.
    pub for_vectors: Option<bool>,
}

pub const PROCESSORS: [Template; 9] = [
    Template {
        name: "Invert",
        label: "Invert",
        parameters: &[],
        switches: &[],
        for_vectors: Some(false),
    },
    Template {
        name: "Scale",
        label: "Scale",
        parameters: &[("factor", 1.0)],
        switches: &[],
        for_vectors: Some(false),
    },
    Template {
        name: "Clamp",
        label: "Clamp",
        parameters: &[("min", 0.0), ("max", 1.0)],
        switches: &[],
        for_vectors: Some(false),
    },
    Template {
        name: "Normalize",
        label: "Normalize",
        parameters: &[("min", 0.0), ("max", 1.0), ("zero", 0.0)],
        switches: &[],
        for_vectors: Some(false),
    },
    Template {
        name: "AxisDeadzone",
        label: "Axis Deadzone",
        parameters: &[("min", DEAD_ZONE[0]), ("max", DEAD_ZONE[1])],
        switches: &[],
        for_vectors: Some(false),
    },
    Template {
        name: "InvertVector2",
        label: "Invert Vector 2",
        parameters: &[("invertX", 1.0), ("invertY", 1.0)],
        switches: &["invertX", "invertY"],
        for_vectors: Some(true),
    },
    Template {
        name: "ScaleVector2",
        label: "Scale Vector 2",
        parameters: &[("x", 1.0), ("y", 1.0)],
        switches: &[],
        for_vectors: Some(true),
    },
    Template {
        name: "NormalizeVector2",
        label: "Normalize Vector 2",
        parameters: &[],
        switches: &[],
        for_vectors: Some(true),
    },
    Template {
        name: "StickDeadzone",
        label: "Stick Deadzone",
        parameters: &[("min", DEAD_ZONE[0]), ("max", DEAD_ZONE[1])],
        switches: &[],
        for_vectors: Some(true),
    },
];

pub const INTERACTIONS: [Template; 3] = [
    Template {
        name: "Hold",
        label: "Hold",
        parameters: &[("duration", 0.4)],
        switches: &[],
        for_vectors: None,
    },
    Template {
        name: "Tap",
        label: "Tap",
        parameters: &[("duration", 0.2)],
        switches: &[],
        for_vectors: None,
    },
    Template {
        name: "MultiTap",
        label: "Multi Tap",
        parameters: &[("tapCount", 2.0), ("tapTime", 0.2), ("tapDelay", 0.75)],
        switches: &[],
        for_vectors: None,
    },
];

fn find_template(name: &str) -> Option<&'static Template> {
    let mut all = PROCESSORS.iter().chain(&INTERACTIONS);
    all.find(|template| template.name.eq_ignore_ascii_case(name))
}

/// Changes the value of a control or an action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Processor {
    Scale([f32; 2]),
    Clamp([f32; 2]),
    Normalize { min: f32, max: f32, zero: f32 },
    AxisDeadZone([f32; 2]),
    NormalizeVector,
    StickDeadZone([f32; 2]),
}

impl Processor {
    pub fn new(description: &Parameterized) -> Option<Self> {
        let get = |name: &str, default| description.get_or(name, default);
        let limits = || {
            [
                get("min", DEAD_ZONE[0]),
                // Some versions of Unity write 0 for the default.
                Some(get("max", DEAD_ZONE[1]))
                    .filter(|max| *max > 0.0)
                    .unwrap_or(DEAD_ZONE[1]),
            ]
        };
        let sign = |name| if get(name, 1.0) != 0.0 { -1.0 } else { 1.0 };
        Some(match description.name.to_ascii_lowercase().as_str() {
            "invert" => Self::Scale([-1.0, -1.0]),
            "scale" => Self::Scale([get("factor", 1.0); 2]),
            "clamp" => Self::Clamp([get("min", 0.0), get("max", 1.0)]),
            "normalize" => Self::Normalize {
                min: get("min", 0.0),
                max: get("max", 1.0),
                zero: get("zero", 0.0),
            },
            "axisdeadzone" => Self::AxisDeadZone(limits()),
            "invertvector2" => Self::Scale([sign("invertX"), sign("invertY")]),
            "scalevector2" => Self::Scale([get("x", 1.0), get("y", 1.0)]),
            "normalizevector2" => Self::NormalizeVector,
            "stickdeadzone" => Self::StickDeadZone(limits()),
            _ => return None,
        })
    }

    /// Reads a list and reports what is unknown.
    pub fn parse_list(text: &str) -> Vec<Self> {
        Parameterized::parse_list(text)
            .iter()
            .filter_map(|description| {
                let processor = Self::new(description);
                if processor.is_none() {
                    log::warn!("there is no input processor `{}`", description.name);
                }
                processor
            })
            .collect()
    }

    pub fn apply(self, [x, y]: [f32; 2]) -> [f32; 2] {
        match self {
            Self::Scale(factors) => [x * factors[0], y * factors[1]],
            Self::Clamp([min, max]) => [x.max(min).min(max), y],
            Self::Normalize { min, max, zero } => {
                let range = max - min;
                if range.abs() < 1e-6 {
                    return [0.0, y];
                }
                let normalized = |value: f32| ((value - min) / range).clamp(0.0, 1.0);
                let middle = normalized(zero);
                let value = normalized(x);
                // With a zero in between, values reach from -1 to 1.
                let value = if middle <= 0.0 {
                    value
                } else if value >= middle {
                    (value - middle) / (1.0 - middle).max(1e-6)
                } else {
                    (value - middle) / middle
                };
                [value, y]
            }
            Self::AxisDeadZone(limits) => dead_zone([x, 0.0], limits),
            Self::StickDeadZone(limits) => dead_zone([x, y], limits),
            Self::NormalizeVector => {
                let length = x.hypot(y);
                if length > 1e-6 {
                    [x / length, y / length]
                } else {
                    [0.0; 2]
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_can_be_read_and_written() {
        let text = "InvertVector2(invertX=false,invertY=true);ScaleVector2(x=2,y=0.5)";
        let list = Parameterized::parse_list(text);
        assert_eq!(Parameterized::write_list(&list), text);
        let processors = Processor::parse_list(text);
        let value = processors
            .iter()
            .fold([1.0, 1.0], |value, processor| processor.apply(value));
        assert_eq!(value, [2.0, -0.5]);
        assert!(Parameterized::parse_list("").is_empty());
        for template in PROCESSORS {
            let description = Parameterized {
                name: template.name.to_owned(),
                parameters: Vec::new(),
            };
            assert!(Processor::new(&description).is_some(), "{}", template.name);
        }
    }

    #[test]
    fn values_are_normalized() {
        let apply = |text: &str, x| Processor::parse_list(text)[0].apply([x, 0.0])[0];
        assert_eq!(apply("Normalize(min=0,max=10)", 5.0), 0.5);
        assert_eq!(apply("Normalize(min=-10,max=10,zero=0)", -5.0), -0.5);
        assert_eq!(apply("Clamp(min=-1,max=1)", 7.0), 1.0);
        assert_eq!(apply("AxisDeadzone(min=0.2,max=1)", -0.1), 0.0);
        assert_eq!(apply("Invert", 1.0), -1.0);
    }
}
