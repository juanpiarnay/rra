//! rra driver for the port: same protocol, same inputs, same error messages as original/driver.py.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, BufWriter, Write};

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

fn int(v: &Value) -> Result<i64, String> {
    v.as_i64().filter(|_| !v.is_boolean()).ok_or_else(|| format!("TypeError: expected int, got {}", type_name(v)))
}

fn call(name: &str, args: &[Value]) -> Result<Value, String> {
    let arg = |i: usize| args.get(i).unwrap_or(&Value::Null);
    match name {
        "to_roman" => to_roman_checked(arg(0)).map(Value::from),
        "bucket" => textkit::bucket(int(arg(0))?, int(arg(1))?).map(Value::from),
        "normalize" => match arg(0) {
            Value::String(s) => Ok(json!(textkit::normalize(s))),
            v => Err(format!("AttributeError: '{}' object has no attribute 'split'", type_name(v))),
        },
        "average" => {
            let xs: Option<Vec<f64>> = arg(0).as_array().map(|a| a.iter().filter_map(Value::as_f64).collect());
            textkit::average(&xs.unwrap_or_default()).map(|m| json!(m))
        }
        other => Err(format!("AttributeError: module 'textkit' has no attribute '{other}'")),
    }
}

fn to_roman_checked(v: &Value) -> Result<String, String> {
    textkit::to_roman(int(v)?)
}

fn main() {
    let mut input = BufReader::new(std::io::stdin());
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut line = String::new();
    while input.read_line(&mut line).unwrap_or(0) > 0 {
        let r: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        let args = r["args"].as_array().cloned().unwrap_or_default();
        let resp = match call(r["fn"].as_str().unwrap_or(""), &args) {
            Ok(v) => json!({"id": r["id"], "ok": v}),
            Err(e) => json!({"id": r["id"], "error": e}),
        };
        let _ = writeln!(out, "{resp}");
        if input.buffer().is_empty() {
            let _ = out.flush();
        }
        line.clear();
    }
    let _ = out.flush();
}
