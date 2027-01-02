/// What a page shows: numbers, words, lists and groups with names.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i32),
    Float(f64),
    Text(String),
    List(Vec<Value>),
    Map(Vec<(&'static str, Value)>),
}

impl Value {
    /// For `Reader::node` of ui.cpp.
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        let text = |out: &mut Vec<u8>, s: &str| {
            out.extend((s.len() as u32).to_ne_bytes());
            out.extend(s.as_bytes());
        };
        match self {
            Self::Bool(b) => out.extend([0, u8::from(*b)]),
            Self::Int(i) => {
                out.push(1);
                out.extend(i.to_ne_bytes());
            }
            Self::Float(f) => {
                out.push(2);
                out.extend(f.to_ne_bytes());
            }
            Self::Text(s) => {
                out.push(3);
                text(out, s);
            }
            Self::List(items) => {
                out.push(4);
                out.extend((items.len() as u32).to_ne_bytes());
                items.iter().for_each(|i| i.write(out));
            }
            Self::Map(items) => {
                out.push(5);
                out.extend((items.len() as u32).to_ne_bytes());
                for (name, item) in items {
                    text(out, name);
                    item.write(out);
                }
            }
        }
    }

    /// The same kind of value, from what a control of a page says.
    pub(crate) fn typed(&self, s: &str) -> Self {
        match self {
            Self::Bool(_) => Self::Bool(matches!(s, "1" | "true")),
            Self::Int(old) => Self::Int(s.parse().unwrap_or(*old)),
            Self::Float(old) => Self::Float(s.parse().unwrap_or(*old)),
            _ => Self::Text(s.to_owned()),
        }
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Self::Int(v)
    }
}
impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Self::Float(f64::from(v))
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Self::Text(v.to_owned())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Self::Text(v)
    }
}
impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(v: Vec<T>) -> Self {
        Self::List(v.into_iter().map(Into::into).collect())
    }
}
