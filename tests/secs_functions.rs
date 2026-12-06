//! Port of tests/test_secs_functions.py

use std::sync::Arc;

use secsgem::secs::functions::*;
use secsgem::secs::{Value, Variable};
use secsgem::{vlist, Error};

/// Port of `testSecsFunctionNoData`.
macro_rules! no_data_tests {
    ($module:ident, $cls:ident) => {
        mod $module {
            use super::*;

            #[test]
            fn constructor() {
                $cls::new();
            }

            #[test]
            fn encoder() {
                let function = $cls::new();

                assert_eq!(function.encode().unwrap(), b"");
            }

            #[test]
            fn decoder() {
                let mut function = $cls::new();
                function.decode(b"").unwrap();
            }
        }
    };
}

/// Port of `testSecsFunctionSingleVariable`.
macro_rules! single_variable_tests {
    ($module:ident, $cls:ident, $value1:expr, $value2:expr, $encoded1:expr) => {
        mod $module {
            use super::*;

            #[test]
            fn constructor() {
                let function = $cls::with($value1).unwrap();

                assert_eq!(function.get(), Value::from($value1));
            }

            #[test]
            fn multiple_instances() {
                let mut function1 = $cls::new();
                let mut function2 = $cls::new();

                function1.set($value1).unwrap();
                function2.set($value2).unwrap();

                assert_eq!(function1.get(), Value::from($value1));
                assert_eq!(function2.get(), Value::from($value2));
            }

            #[test]
            fn encoder() {
                let function = $cls::with($value1).unwrap();

                assert_eq!(function.encode().unwrap(), $encoded1.to_vec());
            }

            #[test]
            fn decoder() {
                let mut function = $cls::new();
                function.decode($encoded1).unwrap();

                assert_eq!(function.get(), Value::from($value1));
            }
        }
    };
}

no_data_tests!(s00e00, SecsS00F00);
no_data_tests!(s01e00, SecsS01F00);
no_data_tests!(s01e01, SecsS01F01);
no_data_tests!(s02e00, SecsS02F00);
single_variable_tests!(s02e16, SecsS02F16, 217, 135, b"!\x01\xd9");
single_variable_tests!(s02e34, SecsS02F34, 217, 135, b"!\x01\xd9");
single_variable_tests!(s02e36, SecsS02F36, 217, 135, b"!\x01\xd9");
single_variable_tests!(s02e38, SecsS02F38, 217, 135, b"!\x01\xd9");
no_data_tests!(s05e00, SecsS05F00);
single_variable_tests!(s05e02, SecsS05F02, 217, 135, b"!\x01\xd9");
no_data_tests!(s06e00, SecsS06F00);
single_variable_tests!(s06e12, SecsS06F12, 217, 135, b"!\x01\xd9");
no_data_tests!(s07e00, SecsS07F00);
single_variable_tests!(s07e02, SecsS07F02, 217, 135, b"!\x01\xd9");
single_variable_tests!(s07e04, SecsS07F04, 217, 135, b"!\x01\xd9");
single_variable_tests!(s07e05, SecsS07F05, "testString", "135", b"A\ntestString");
single_variable_tests!(s07e18, SecsS07F18, 217, 135, b"!\x01\xd9");
no_data_tests!(s07e19, SecsS07F19);
no_data_tests!(s09e00, SecsS09F00);
no_data_tests!(s10e00, SecsS10F00);
single_variable_tests!(s10e02, SecsS10F02, 217, 135, b"!\x01\xd9");
single_variable_tests!(s10e04, SecsS10F04, 217, 135, b"!\x01\xd9");

// testFunctionBase

/// Rust stand-in for Python's `item[index] = value` on a binary function body.
fn set_binary_item(function: &mut StreamFunction, index: usize, value: u8) -> secsgem::Result<()> {
    match function.data_mut().expect("function has data") {
        Variable::Binary(binary) => binary.set_item(index, value),
        other => panic!("expected binary variable, got {other:?}"),
    }
}

#[test]
fn getitem_on_array() {
    let item = SecsS01F03::with(vlist!["test1", "test2"]).unwrap();

    assert_eq!(item.at(0).unwrap().get(), Value::from("test1"));
}

#[test]
fn setitem_on_array() {
    let mut item = SecsS01F03::with(vlist!["test1", "test2"]).unwrap();

    item.data_mut()
        .unwrap()
        .at_mut(0)
        .unwrap()
        .set("test3")
        .unwrap();

    assert_eq!(item.at(0).unwrap().get(), Value::from("test3"));
}

#[test]
fn len_on_array() {
    let item = SecsS01F03::with(vlist!["test1", "test2"]).unwrap();

    assert_eq!(item.len(), 2);
}

#[test]
fn append_on_array() {
    let mut item = SecsS01F03::with(vlist!["test1", "test2"]).unwrap();

    item.append("test3").unwrap();

    assert_eq!(item.at(2).unwrap().get(), Value::from("test3"));
}

#[test]
fn getitem_on_uninitialized_non_array() {
    let item = SecsS01F16::new();

    assert_eq!(item.data().unwrap().item(0), Some(Value::from(0)));

    // IndexError
    assert_eq!(item.data().unwrap().item(1), None);
}

#[test]
fn setitem_on_uninitialized_non_array() {
    let mut item = SecsS01F16::new();

    set_binary_item(&mut item, 0, 11).unwrap();

    assert!(matches!(
        set_binary_item(&mut item, 1, 11),
        Err(Error::Index(_))
    ));
}

#[test]
fn getitem_on_non_array() {
    let item = SecsS01F16::with(10).unwrap();

    assert_eq!(item.data().unwrap().item(0), Some(Value::from(10)));

    // IndexError
    assert_eq!(item.data().unwrap().item(1), None);
}

#[test]
fn setitem_on_non_array() {
    let mut item = SecsS01F16::with(10).unwrap();

    set_binary_item(&mut item, 0, 11).unwrap();

    assert!(matches!(
        set_binary_item(&mut item, 1, 11),
        Err(Error::Index(_))
    ));
}

#[test]
fn len_on_non_array() {
    let item = SecsS01F16::with(10).unwrap();

    let _ = item.len();
}

#[test]
fn append_on_non_array() {
    let mut item = SecsS01F16::with(10).unwrap();

    // AttributeError
    assert!(item.append(20).is_err());
}

#[test]
fn get_attr_on_non_list() {
    let item = SecsS01F16::with(10).unwrap();

    // AttributeError
    assert!(item.field("Item1").is_none());
}

#[test]
fn set_attr_on_non_list() {
    let mut item = SecsS01F16::with(10).unwrap();

    // AttributeError
    assert!(item.set_field("Item1", 11).is_err());
}

#[test]
fn repr() {
    let item = SecsS01F16::with(10).unwrap();

    assert_eq!(item.to_string(), "S1F16\n  <B 0xa> .");
}

#[test]
fn repr_header_only() {
    let item = SecsS01F01::new();

    assert_eq!(item.to_string(), "S1F1 W .");
}

#[test]
fn class_repr() {
    assert_eq!(SecsS01F16::def().to_string(), "OFLACK: B[1]");
}

#[test]
fn class_repr_header_only() {
    assert_eq!(SecsS01F01::def().to_string(), "Header only");
}

// parametrized over all predefined functions

#[test]
fn stream_number() {
    let functions = StreamsFunctions::new();
    for def in all() {
        let found = functions
            .function(def.stream, def.function)
            .expect("function registered");
        assert_eq!(found.stream, def.stream);
        assert!(Arc::ptr_eq(&found, &def));
    }
    assert_eq!(SecsS01F16::STREAM, SecsS01F16::def().stream);
    assert_eq!(SecsS10F04::STREAM, SecsS10F04::def().stream);
}

#[test]
fn function_number() {
    let functions = StreamsFunctions::new();
    for def in all() {
        let found = functions
            .function(def.stream, def.function)
            .expect("function registered");
        assert_eq!(found.function, def.function);
        assert!(Arc::ptr_eq(&found, &def));
    }
    assert_eq!(SecsS01F16::FUNCTION, SecsS01F16::def().function);
    assert_eq!(SecsS10F04::FUNCTION, SecsS10F04::def().function);
}
