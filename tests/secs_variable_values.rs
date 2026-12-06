//! Port of the `GoodBadLists` / `TestSecsVar*Values` classes from
//! `tests/test_secs_variables.py` (good/bad value tables for set/get/supports_value).
//!
//! Every value case of the Python tables is listed below, except the Python `complex`
//! values (`1j`), which have no Rust `Value` counterpart. Python tuples and lists both map
//! to `Value::List`, `bytes`/`bytearray` map to `Value::Bytes`. A `LENGTH` of -1 means the
//! variable was created without a count.

use secsgem::secs::{Value, VarType, Variable};

struct Case {
    length: i64,
    value: Value,
    result: Value,
}

fn c(length: i64, value: Value, result: Value) -> Case {
    Case {
        length,
        value,
        result,
    }
}

#[allow(non_snake_case)]
fn B(v: bool) -> Value {
    Value::Bool(v)
}

#[allow(non_snake_case)]
fn I(v: i128) -> Value {
    Value::Int(v)
}

#[allow(non_snake_case)]
fn F(v: f64) -> Value {
    Value::Float(v)
}

#[allow(non_snake_case)]
fn S(v: &str) -> Value {
    Value::Str(v.to_string())
}

#[allow(non_snake_case)]
fn Y(v: &[u8]) -> Value {
    Value::Bytes(v.to_vec())
}

#[allow(non_snake_case)]
fn L(v: Vec<Value>) -> Value {
    Value::List(v)
}

fn create(typ: VarType, length: i64) -> Variable {
    typ.create(length)
}

/// Python `goodAssignmentCheck`: `set(VALUE)` succeeds and `get() == RESULT`.
fn good_assignment(typ: VarType, cases: Vec<Case>) {
    let mut failures = Vec::new();
    for case in &cases {
        let mut var = create(typ, case.length);
        match var.set(case.value.clone()) {
            Ok(()) => {
                let got = var.get();
                if got != case.result {
                    failures.push(format!(
                        "{typ} (count={}) set({}) -> get() = {got}, expected {}",
                        case.length, case.value, case.result
                    ));
                }
            }
            Err(err) => failures.push(format!(
                "{typ} (count={}) set({}) failed unexpectedly: {err:?}",
                case.length, case.value
            )),
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} failures:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

/// Python `badAssignmentCheck`: `set(VALUE)` raises `ValueError` or `TypeError`.
fn bad_assignment(typ: VarType, cases: Vec<Case>) {
    let mut failures = Vec::new();
    for case in &cases {
        let mut var = create(typ, case.length);
        match var.set(case.value.clone()) {
            Ok(()) => failures.push(format!(
                "{typ} (count={}) set({}) unexpectedly succeeded, get() = {}",
                case.length,
                case.value,
                var.get()
            )),
            Err(secsgem::Error::Value(_) | secsgem::Error::Type(_)) => {}
            Err(err) => failures.push(format!(
                "{typ} (count={}) set({}) failed with wrong error kind: {err:?}",
                case.length, case.value
            )),
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} failures:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

/// Python `goodSupportedCheck`: `supports_value(VALUE)` is true.
fn good_supported(typ: VarType, cases: Vec<Case>) {
    let failures: Vec<String> = cases
        .iter()
        .filter(|case| !create(typ, case.length).supports_value(&case.value))
        .map(|case| {
            format!(
                "{typ} (count={}) supports_value({}) is false",
                case.length, case.value
            )
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} failures:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

/// Python `badSupportedCheck`: `supports_value(VALUE)` is false.
fn bad_supported(typ: VarType, cases: Vec<Case>) {
    let failures: Vec<String> = cases
        .iter()
        .filter(|case| create(typ, case.length).supports_value(&case.value))
        .map(|case| {
            format!(
                "{typ} (count={}) supports_value({}) is true",
                case.length, case.value
            )
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} failures:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

macro_rules! value_tests {
    ($($module:ident: $typ:ident => $good:ident, $bad:ident;)*) => {
        $(
            mod $module {
                use super::*;

                #[test]
                fn test_good_assignment() {
                    good_assignment(VarType::$typ, $good());
                }

                #[test]
                fn test_bad_assignment() {
                    bad_assignment(VarType::$typ, $bad());
                }

                #[test]
                fn test_good_supported() {
                    good_supported(VarType::$typ, $good());
                }

                #[test]
                fn test_bad_supported() {
                    bad_supported(VarType::$typ, $bad());
                }
            }
        )*
    };
}

value_tests! {
    test_secs_var_binary_values: Binary => binary_good, binary_bad;
    test_secs_var_boolean_values: Boolean => boolean_good, boolean_bad;
    test_secs_var_string_values: String => string_good, string_bad;
    test_secs_var_i8_values: I8 => i8_good, i8_bad;
    test_secs_var_i1_values: I1 => i1_good, i1_bad;
    test_secs_var_i2_values: I2 => i2_good, i2_bad;
    test_secs_var_i4_values: I4 => i4_good, i4_bad;
    test_secs_var_f8_values: F8 => f8_good, f8_bad;
    test_secs_var_f4_values: F4 => f4_good, f4_bad;
    test_secs_var_u8_values: U8 => u8_good, u8_bad;
    test_secs_var_u1_values: U1 => u1_good, u1_bad;
    test_secs_var_u2_values: U2 => u2_good, u2_bad;
    test_secs_var_u4_values: U4 => u4_good, u4_bad;
}

// ---------------------------------------------------------------------------------------------
// Value tables (generated from the Python test tables; Python `complex` values omitted).
// ---------------------------------------------------------------------------------------------

fn binary_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(255), I(255)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(255), I(255)),
        c(-1, S("TEST1"), Y(b"TEST1")),
        c(
            -1,
            Y(b"1234QWERasdf.-+ \x0a\x0d\x09\x01 W \xb1"),
            Y(b"1234QWERasdf.-+ \x0a\x0d\x09\x01 W \xb1"),
        ),
        c(5, S("TEST1"), Y(b"TEST1")),
        c(-1, S("TEST1"), Y(b"TEST1")),
        c(
            -1,
            S("1234QWERasdf.-+ \u{a}\u{d}\u{9}\u{1} W"),
            Y(b"1234QWERasdf.-+ \x0a\x0d\x09\x01 W"),
        ),
        c(5, S("TEST1"), Y(b"TEST1")),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            Y(b"\x00\x01\x00\x00"),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Y(b"\x00\x01\x05 \x10\xff"),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Y(b"\x00\x01\x05 \x10\xff"),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Y(b"\x00\x01\x05 \x10\xff"),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Y(b"\x00\x01\x05 \x10\xff"),
        ),
        c(-1, Y(b"\x00\x01\x05 \x10\xff"), Y(b"\x00\x01\x05 \x10\xff")),
        c(6, Y(b"\x00\x01\x05 \x10\xff"), Y(b"\x00\x01\x05 \x10\xff")),
    ]
}

fn binary_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(265), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(265), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, L(vec![I(1), I(-1), I(256), I(5)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(-1, L(vec![I(1), I(-1), I(256), I(5)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn boolean_good() -> Vec<Case> {
    vec![
        c(-1, B(true), B(true)),
        c(-1, B(false), B(false)),
        c(-1, I(0), B(false)),
        c(-1, I(1), B(true)),
        c(-1, I(0), B(false)),
        c(-1, I(1), B(true)),
        c(-1, S("YES"), B(true)),
        c(-1, S("tRuE"), B(true)),
        c(-1, S("No"), B(false)),
        c(-1, S("False"), B(false)),
        c(-1, S("YES"), B(true)),
        c(-1, S("tRuE"), B(true)),
        c(-1, S("No"), B(false)),
        c(-1, S("False"), B(false)),
        c(
            -1,
            L(vec![B(true), B(false), B(true)]),
            L(vec![B(true), B(false), B(true)]),
        ),
        c(
            3,
            L(vec![B(true), B(false), B(true)]),
            L(vec![B(true), B(false), B(true)]),
        ),
        c(
            -1,
            L(vec![I(1), I(0), I(1)]),
            L(vec![B(true), B(false), B(true)]),
        ),
        c(
            -1,
            L(vec![S("True"), S("False"), S("True")]),
            L(vec![B(true), B(false), B(true)]),
        ),
        c(
            -1,
            L(vec![S("YES"), S("no"), S("yes")]),
            L(vec![B(true), B(false), B(true)]),
        ),
        c(
            -1,
            L(vec![B(true), B(false), B(true)]),
            L(vec![B(true), B(false), B(true)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x00\x01"),
            L(vec![B(false), B(true), B(false), B(true)]),
        ),
        c(
            4,
            Y(b"\x00\x01\x00\x01"),
            L(vec![B(false), B(true), B(false), B(true)]),
        ),
    ]
}

fn boolean_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(2), Value::None),
        c(-1, I(265), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(2), Value::None),
        c(-1, I(265), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(-1, L(vec![I(1), I(-1), I(256), I(5)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(2, L(vec![B(true), B(false), B(true)]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(-1, L(vec![I(1), I(-1), I(256), I(5)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(2, L(vec![B(true), B(false), B(true)]), Value::None),
        c(3, Y(b"\x00\x01\x00\x01"), Value::None),
        c(-1, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
        c(6, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn string_good() -> Vec<Case> {
    vec![
        c(-1, B(true), S("True")),
        c(-1, B(false), S("False")),
        c(-1, F(1.0), S("1.0")),
        c(-1, F(100000000.123), S("100000000.123")),
        c(-1, F(-1.0), S("-1.0")),
        c(-1, I(-1), S("-1")),
        c(-1, I(0), S("0")),
        c(-1, I(1), S("1")),
        c(-1, I(2), S("2")),
        c(-1, I(265), S("265")),
        c(-1, I(-1), S("-1")),
        c(-1, I(0), S("0")),
        c(-1, I(1), S("1")),
        c(-1, I(2), S("2")),
        c(-1, I(265), S("265")),
        c(-1, S("YES"), S("YES")),
        c(-1, S("tRuE"), S("tRuE")),
        c(-1, S("No"), S("No")),
        c(-1, S("False"), S("False")),
        c(-1, S("YES"), S("YES")),
        c(-1, S("tRuE"), S("tRuE")),
        c(-1, S("No"), S("No")),
        c(-1, S("False"), S("False")),
        c(-1, S("JOS\u{c9}"), S("JOS\u{c9}")),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            S("\u{0}\u{1}\u{0}\u{0}"),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            S("\u{0}\u{1}\u{5} \u{10}\u{7f}"),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            S("\u{0}\u{1}\u{5} \u{10}\u{7f}"),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            S("\u{0}\u{1}\u{5} \u{10}\u{ff}"),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            S("\u{0}\u{1}\u{5} \u{10}\u{7f}"),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            S("\u{0}\u{1}\u{5} \u{10}\u{7f}"),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            S("\u{0}\u{1}\u{5} \u{10}\u{ff}"),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\x7f"),
            S("\u{0}\u{1}\u{5} \u{10}\u{7f}"),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\x7f"),
            S("\u{0}\u{1}\u{5} \u{10}\u{7f}"),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            S("\u{0}\u{1}\u{5} \u{10}\u{ff}"),
        ),
    ]
}

fn string_bad() -> Vec<Case> {
    vec![
        c(1, F(100000000.123), Value::None),
        c(1, I(265), Value::None),
        c(1, I(265), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("ABRA\u{103} JOS\u{c9}"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, L(vec![I(1), I(-1), I(256), I(5)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(256)]),
            Value::None,
        ),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            Value::None,
        ),
        c(-1, L(vec![I(1), I(-1), I(256), I(5)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(256)]),
            Value::None,
        ),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\x7f"), Value::None),
    ]
}

fn i8_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, I(-9223372036854775808), I(-9223372036854775808)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(9223372036854775807), I(9223372036854775807)),
        c(-1, I(-9223372036854775808), I(-9223372036854775808)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(9223372036854775807), I(9223372036854775807)),
        c(-1, S("-9223372036854775808"), I(-9223372036854775808)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("9223372036854775807"), I(9223372036854775807)),
        c(-1, S("-9223372036854775808"), I(-9223372036854775808)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("9223372036854775807"), I(9223372036854775807)),
        c(
            -1,
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
        ),
        c(
            -1,
            L(vec![
                S("-9223372036854775808"),
                I(1),
                S("2"),
                S("9223372036854775807"),
            ]),
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
        ),
        c(
            4,
            L(vec![
                S("-9223372036854775808"),
                I(1),
                S("2"),
                S("9223372036854775807"),
            ]),
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
        ),
        c(
            -1,
            L(vec![
                S("-9223372036854775808"),
                I(1),
                S("2"),
                S("9223372036854775807"),
            ]),
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
        ),
        c(
            4,
            L(vec![
                S("-9223372036854775808"),
                I(1),
                S("2"),
                S("9223372036854775807"),
            ]),
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
    ]
}

fn i8_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-9223372036854775809), Value::None),
        c(-1, I(9223372036854775808), Value::None),
        c(-1, I(-9223372036854775809), Value::None),
        c(-1, I(9223372036854775808), Value::None),
        c(-1, S("-9223372036854775809"), Value::None),
        c(-1, S("9223372036854775808"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("-9223372036854775809"), Value::None),
        c(-1, S("9223372036854775808"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(
            -1,
            L(vec![
                I(-9223372036854775809),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
            Value::None,
        ),
        c(
            -1,
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775808),
            ]),
            Value::None,
        ),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(
            -1,
            L(vec![
                I(-9223372036854775809),
                I(1),
                I(2),
                I(9223372036854775807),
            ]),
            Value::None,
        ),
        c(
            -1,
            L(vec![
                I(-9223372036854775808),
                I(1),
                I(2),
                I(9223372036854775808),
            ]),
            Value::None,
        ),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn i1_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, I(-128), I(-128)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(127), I(127)),
        c(-1, I(-128), I(-128)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(127), I(127)),
        c(-1, S("-128"), I(-128)),
        c(-1, S("1"), I(1)),
        c(-1, S("127"), I(127)),
        c(-1, S("-128"), I(-128)),
        c(-1, S("1"), I(1)),
        c(-1, S("127"), I(127)),
        c(
            -1,
            L(vec![I(-128), I(1), I(2), I(127)]),
            L(vec![I(-128), I(1), I(2), I(127)]),
        ),
        c(
            -1,
            L(vec![S("-128"), I(1), S("2"), S("127")]),
            L(vec![I(-128), I(1), I(2), I(127)]),
        ),
        c(
            4,
            L(vec![S("-128"), I(1), S("2"), S("127")]),
            L(vec![I(-128), I(1), I(2), I(127)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
        ),
        c(
            -1,
            L(vec![I(-128), I(1), I(2), I(127)]),
            L(vec![I(-128), I(1), I(2), I(127)]),
        ),
        c(
            -1,
            L(vec![S("-128"), I(1), S("2"), S("127")]),
            L(vec![I(-128), I(1), I(2), I(127)]),
        ),
        c(
            4,
            L(vec![S("-128"), I(1), S("2"), S("127")]),
            L(vec![I(-128), I(1), I(2), I(127)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\x7f"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\x7f"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
        ),
    ]
}

fn i1_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-129), Value::None),
        c(-1, I(128), Value::None),
        c(-1, I(-129), Value::None),
        c(-1, I(128), Value::None),
        c(-1, S("-129"), Value::None),
        c(-1, S("128"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("-129"), Value::None),
        c(-1, S("128"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, L(vec![I(-129), I(1), I(2), I(127)]), Value::None),
        c(-1, L(vec![I(-128), I(1), I(2), I(128)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            Value::None,
        ),
        c(-1, L(vec![I(-129), I(1), I(2), I(127)]), Value::None),
        c(-1, L(vec![I(-128), I(1), I(2), I(128)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(127)]),
            Value::None,
        ),
        c(-1, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
        c(5, Y(b"\x00\x01\x05 \x10\x7f"), Value::None),
    ]
}

fn i2_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, I(-32768), I(-32768)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(32767), I(32767)),
        c(-1, I(-32768), I(-32768)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(32767), I(32767)),
        c(-1, S("-32768"), I(-32768)),
        c(-1, S("1"), I(1)),
        c(-1, S("32767"), I(32767)),
        c(-1, S("-32768"), I(-32768)),
        c(-1, S("1"), I(1)),
        c(-1, S("32767"), I(32767)),
        c(
            -1,
            L(vec![I(-32768), I(1), I(2), I(32767)]),
            L(vec![I(-32768), I(1), I(2), I(32767)]),
        ),
        c(
            -1,
            L(vec![S("-32768"), I(1), S("2"), S("32767")]),
            L(vec![I(-32768), I(1), I(2), I(32767)]),
        ),
        c(
            4,
            L(vec![S("-32768"), I(1), S("2"), S("32767")]),
            L(vec![I(-32768), I(1), I(2), I(32767)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            -1,
            L(vec![I(-32768), I(1), I(2), I(32767)]),
            L(vec![I(-32768), I(1), I(2), I(32767)]),
        ),
        c(
            -1,
            L(vec![S("-32768"), I(1), S("2"), S("32767")]),
            L(vec![I(-32768), I(1), I(2), I(32767)]),
        ),
        c(
            4,
            L(vec![S("-32768"), I(1), S("2"), S("32767")]),
            L(vec![I(-32768), I(1), I(2), I(32767)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
    ]
}

fn i2_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-32769), Value::None),
        c(-1, I(32768), Value::None),
        c(-1, I(-32769), Value::None),
        c(-1, I(32768), Value::None),
        c(-1, S("-32769"), Value::None),
        c(-1, S("32768"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("-32769"), Value::None),
        c(-1, S("32768"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, L(vec![I(-32769), I(1), I(2), I(32767)]), Value::None),
        c(-1, L(vec![I(-32768), I(1), I(2), I(32768)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(-1, L(vec![I(-32769), I(1), I(2), I(32767)]), Value::None),
        c(-1, L(vec![I(-32768), I(1), I(2), I(32768)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn i4_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, I(-2147483648), I(-2147483648)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(2147483647), I(2147483647)),
        c(-1, I(-2147483648), I(-2147483648)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(2147483647), I(2147483647)),
        c(-1, S("-2147483648"), I(-2147483648)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("2147483647"), I(2147483647)),
        c(-1, S("-2147483648"), I(-2147483648)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("2147483647"), I(2147483647)),
        c(
            -1,
            L(vec![I(-2147483648), I(1), I(2), I(2147483647)]),
            L(vec![I(-2147483648), I(1), I(2), I(2147483647)]),
        ),
        c(
            -1,
            L(vec![S("-2147483648"), I(1), S("2"), S("2147483647")]),
            L(vec![I(-2147483648), I(1), I(2), I(2147483647)]),
        ),
        c(
            4,
            L(vec![S("-2147483648"), I(1), S("2"), S("2147483647")]),
            L(vec![I(-2147483648), I(1), I(2), I(2147483647)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            -1,
            L(vec![I(-2147483648), I(1), I(2), I(2147483647)]),
            L(vec![I(-2147483648), I(1), I(2), I(2147483647)]),
        ),
        c(
            -1,
            L(vec![S("-2147483648"), I(1), S("2"), S("2147483647")]),
            L(vec![I(-2147483648), I(1), I(2), I(2147483647)]),
        ),
        c(
            4,
            L(vec![S("-2147483648"), I(1), S("2"), S("2147483647")]),
            L(vec![I(-2147483648), I(1), I(2), I(2147483647)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
    ]
}

fn i4_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-2147483649), Value::None),
        c(-1, I(2147483648), Value::None),
        c(-1, I(-2147483649), Value::None),
        c(-1, I(2147483648), Value::None),
        c(-1, S("-2147483649"), Value::None),
        c(-1, S("2147483648"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("-2147483649"), Value::None),
        c(-1, S("2147483648"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(
            -1,
            L(vec![I(-2147483649), I(1), I(2), I(2147483647)]),
            Value::None,
        ),
        c(
            -1,
            L(vec![I(-2147483648), I(1), I(2), I(2147483648)]),
            Value::None,
        ),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(
            -1,
            L(vec![I(-2147483649), I(1), I(2), I(2147483647)]),
            Value::None,
        ),
        c(
            -1,
            L(vec![I(-2147483648), I(1), I(2), I(2147483648)]),
            Value::None,
        ),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn f8_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, F(-1.79769e+308), F(-1.79769e+308)),
        c(-1, F(1.0), F(1.0)),
        c(-1, F(100000000.123), F(100000000.123)),
        c(-1, F(-1.0), F(-1.0)),
        c(-1, F(1.79769e+308), F(1.79769e+308)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("-1.79769e+308"), F(-1.79769e+308)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("1.79769e+308"), F(1.79769e+308)),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
    ]
}

fn f8_bad() -> Vec<Case> {
    vec![
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn f4_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, F(-3.40282e+38), F(-3.40282e+38)),
        c(-1, F(1.0), F(1.0)),
        c(-1, F(100000000.123), F(100000000.123)),
        c(-1, F(-1.0), F(-1.0)),
        c(-1, F(3.40282e+38), F(3.40282e+38)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(-1), I(-1)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("-3.40282e+38"), F(-3.40282e+38)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("3.40282e+38"), F(3.40282e+38)),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(-1, L(vec![I(-10), I(-100)]), L(vec![I(-10), I(-100)])),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
    ]
}

fn f4_bad() -> Vec<Case> {
    vec![
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn u8_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(18446744073709551615), I(18446744073709551615)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(18446744073709551615), I(18446744073709551615)),
        c(-1, S("0"), I(0)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("18446744073709551615"), I(18446744073709551615)),
        c(-1, S("0"), I(0)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("18446744073709551615"), I(18446744073709551615)),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(18446744073709551615)]),
            L(vec![I(0), I(1), I(2), I(18446744073709551615)]),
        ),
        c(
            -1,
            L(vec![S("0"), I(1), S("2"), S("18446744073709551615")]),
            L(vec![I(0), I(1), I(2), I(18446744073709551615)]),
        ),
        c(
            4,
            L(vec![S("0"), I(1), S("2"), S("18446744073709551615")]),
            L(vec![I(0), I(1), I(2), I(18446744073709551615)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(18446744073709551615)]),
            L(vec![I(0), I(1), I(2), I(18446744073709551615)]),
        ),
        c(
            -1,
            L(vec![S("0"), I(1), S("2"), S("18446744073709551615")]),
            L(vec![I(0), I(1), I(2), I(18446744073709551615)]),
        ),
        c(
            4,
            L(vec![S("0"), I(1), S("2"), S("18446744073709551615")]),
            L(vec![I(0), I(1), I(2), I(18446744073709551615)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
    ]
}

fn u8_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(18446744073709551616), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(18446744073709551616), Value::None),
        c(-1, S("-1"), Value::None),
        c(-1, S("18446744073709551616"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("-1"), Value::None),
        c(-1, S("18446744073709551616"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(
            -1,
            L(vec![I(-1), I(1), I(2), I(18446744073709551615)]),
            Value::None,
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(18446744073709551616)]),
            Value::None,
        ),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(
            -1,
            L(vec![I(-1), I(1), I(2), I(18446744073709551615)]),
            Value::None,
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(18446744073709551616)]),
            Value::None,
        ),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn u1_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(255), I(255)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(255), I(255)),
        c(-1, S("0"), I(0)),
        c(-1, S("1"), I(1)),
        c(-1, S("255"), I(255)),
        c(-1, S("0"), I(0)),
        c(-1, S("1"), I(1)),
        c(-1, S("255"), I(255)),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(255)]),
            L(vec![I(0), I(1), I(2), I(255)]),
        ),
        c(
            -1,
            L(vec![S("0"), I(1), S("2"), S("255")]),
            L(vec![I(0), I(1), I(2), I(255)]),
        ),
        c(
            4,
            L(vec![S("0"), I(1), S("2"), S("255")]),
            L(vec![I(0), I(1), I(2), I(255)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(255)]),
            L(vec![I(0), I(1), I(2), I(255)]),
        ),
        c(
            -1,
            L(vec![S("0"), I(1), S("2"), S("255")]),
            L(vec![I(0), I(1), I(2), I(255)]),
        ),
        c(
            4,
            L(vec![S("0"), I(1), S("2"), S("255")]),
            L(vec![I(0), I(1), I(2), I(255)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
    ]
}

fn u1_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(256), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(256), Value::None),
        c(-1, S("-1"), Value::None),
        c(-1, S("256"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("-1"), Value::None),
        c(-1, S("256"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, L(vec![I(-1), I(1), I(2), I(255)]), Value::None),
        c(-1, L(vec![I(0), I(1), I(2), I(256)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(-1, L(vec![I(-1), I(1), I(2), I(255)]), Value::None),
        c(-1, L(vec![I(0), I(1), I(2), I(256)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn u2_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(65535), I(65535)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(65535), I(65535)),
        c(-1, S("0"), I(0)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("0"), I(0)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("65535"), I(65535)),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(65535)]),
            L(vec![I(0), I(1), I(2), I(65535)]),
        ),
        c(
            -1,
            L(vec![S("0"), I(1), S("2"), S("65535")]),
            L(vec![I(0), I(1), I(2), I(65535)]),
        ),
        c(
            4,
            L(vec![S("0"), I(1), S("2"), S("65535")]),
            L(vec![I(0), I(1), I(2), I(65535)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(65535)]),
            L(vec![I(0), I(1), I(2), I(65535)]),
        ),
        c(
            -1,
            L(vec![S("0"), I(1), S("2"), S("65535")]),
            L(vec![I(0), I(1), I(2), I(65535)]),
        ),
        c(
            4,
            L(vec![S("0"), I(1), S("2"), S("65535")]),
            L(vec![I(0), I(1), I(2), I(65535)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
    ]
}

fn u2_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(65536), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(65536), Value::None),
        c(-1, S("-1"), Value::None),
        c(-1, S("65536"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("-1"), Value::None),
        c(-1, S("65536"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, L(vec![I(-1), I(1), I(2), I(65535)]), Value::None),
        c(-1, L(vec![I(0), I(1), I(2), I(65536)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(-1, L(vec![I(-1), I(1), I(2), I(65535)]), Value::None),
        c(-1, L(vec![I(0), I(1), I(2), I(65536)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}

fn u4_good() -> Vec<Case> {
    vec![
        c(-1, B(true), I(1)),
        c(-1, B(false), I(0)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(4294967295), I(4294967295)),
        c(-1, I(0), I(0)),
        c(-1, I(1), I(1)),
        c(-1, I(2), I(2)),
        c(-1, I(265), I(265)),
        c(-1, I(4294967295), I(4294967295)),
        c(-1, S("0"), I(0)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("4294967295"), I(4294967295)),
        c(-1, S("0"), I(0)),
        c(-1, S("1"), I(1)),
        c(-1, S("65535"), I(65535)),
        c(-1, S("4294967295"), I(4294967295)),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(4294967295)]),
            L(vec![I(0), I(1), I(2), I(4294967295)]),
        ),
        c(
            -1,
            L(vec![S("0"), I(1), S("2"), S("4294967295")]),
            L(vec![I(0), I(1), I(2), I(4294967295)]),
        ),
        c(
            4,
            L(vec![S("0"), I(1), S("2"), S("4294967295")]),
            L(vec![I(0), I(1), I(2), I(4294967295)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(2), I(4294967295)]),
            L(vec![I(0), I(1), I(2), I(4294967295)]),
        ),
        c(
            -1,
            L(vec![S("0"), I(1), S("2"), S("4294967295")]),
            L(vec![I(0), I(1), I(2), I(4294967295)]),
        ),
        c(
            4,
            L(vec![S("0"), I(1), S("2"), S("4294967295")]),
            L(vec![I(0), I(1), I(2), I(4294967295)]),
        ),
        c(
            -1,
            L(vec![B(false), B(true), B(false), B(false)]),
            L(vec![I(0), I(1), I(0), I(0)]),
        ),
        c(
            -1,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(4294967295)]),
        ),
        c(
            -1,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
        c(
            6,
            Y(b"\x00\x01\x05 \x10\xff"),
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
        ),
    ]
}

fn u4_bad() -> Vec<Case> {
    vec![
        c(-1, F(1.0), Value::None),
        c(-1, F(100000000.123), Value::None),
        c(-1, F(-1.0), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(4294967296), Value::None),
        c(-1, I(-1), Value::None),
        c(-1, I(4294967296), Value::None),
        c(-1, S("-1"), Value::None),
        c(-1, S("4294967296"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, S("-1"), Value::None),
        c(-1, S("4294967296"), Value::None),
        c(-1, S("ABRA\u{c3}O JOS\u{c9}"), Value::None),
        c(-1, S("TEST1"), Value::None),
        c(4, S("TEST1"), Value::None),
        c(-1, L(vec![I(-1), I(1), I(2), I(4294967295)]), Value::None),
        c(-1, L(vec![I(0), I(1), I(2), I(4294967296)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(-1, L(vec![I(-1), I(1), I(2), I(4294967295)]), Value::None),
        c(-1, L(vec![I(0), I(1), I(2), I(4294967296)]), Value::None),
        c(-1, L(vec![S("Test"), S("ASDF")]), Value::None),
        c(
            5,
            L(vec![I(0), I(1), I(5), I(32), I(16), I(255)]),
            Value::None,
        ),
        c(5, Y(b"\x00\x01\x05 \x10\xff"), Value::None),
    ]
}
