//! Port of tests/test_secs_streams_functions.py and tests/test_secs_data_items.py

use std::sync::Arc;

use secsgem::secs::data_items;
use secsgem::secs::functions::SecsS01F00;
use secsgem::secs::{FunctionDef, StreamsFunctions};

/// Port of `DummyS01F00`.
fn dummy_s01f00() -> FunctionDef {
    FunctionDef::new(1, 0, None)
        .with_direction(true, true)
        .with_reply(false, false)
        .with_multi_block(false)
}

// TestStreamsFunctions

#[test]
fn default_values() {
    let sf = StreamsFunctions::new();

    let function = sf.function(1, 0).unwrap();
    assert!(Arc::ptr_eq(&function, &SecsS01F00::def()));
    assert_eq!(*function, *SecsS01F00::def());
}

#[test]
fn update() {
    let sf = StreamsFunctions::new();

    sf.update(dummy_s01f00());

    let function = sf.function(1, 0).unwrap();
    assert!(!Arc::ptr_eq(&function, &SecsS01F00::def()));
    assert_ne!(*function, *SecsS01F00::def());
    assert_eq!(*function, dummy_s01f00());
}

// TestDataItems

#[test]
fn constructor_without_value() {
    assert!(!data_items::ALL.is_empty());

    for def in data_items::ALL {
        let _ = def.create();
    }

    // generated per item constructors
    let _ = data_items::MDLN::new();
    let _ = data_items::ACKC5::new();
}
