//! Port of tests/test_secs_variables.py (lines 1-1853): TestSecsVar ... TestSecsVarU4.

use secsgem::secs::data_items::{DataItemDef, MDLN, OBJACK, SOFTREV, SVID};
use secsgem::secs::variables::{Array, Dynamic};
use secsgem::secs::{vlist, DataFormat, ItemSpec, Value, VarType, Variable};
use secsgem::Error;

// ---------------------------------------------------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------------------------------------------------

fn item(def: &DataItemDef) -> DataFormat {
    DataFormat::item(def.spec())
}

/// Python `List([A, B])`
fn list_of(defs: &[&DataItemDef]) -> Variable {
    DataFormat::list(None, defs.iter().map(|d| item(d)).collect()).generate()
}

/// Python `List([A, B], value)`
fn list_with(defs: &[&DataItemDef], value: impl Into<Value>) -> secsgem::Result<Variable> {
    let mut var = list_of(defs);
    var.set(value)?;
    Ok(var)
}

/// Python `List([MDLN, SOFTREV], ["MDLN", "SOFTREV"])`
fn mdln_softrev() -> Variable {
    list_with(&[&MDLN::DEF, &SOFTREV::DEF], vlist!["MDLN", "SOFTREV"]).unwrap()
}

/// Python `List([OBJACK, SOFTREV], [0, "SOFTREV"])`
fn objack_softrev() -> Variable {
    list_with(&[&OBJACK::DEF, &SOFTREV::DEF], vlist![0, "SOFTREV"]).unwrap()
}

/// Python `Array(item_def, value)`
fn array_with(def: &DataItemDef, value: impl Into<Value>) -> secsgem::Result<Variable> {
    Variable::array(item(def), value)
}

/// Python `Array(item_def, count=count)`
fn array_count(def: &DataItemDef, count: i64) -> Variable {
    Variable::Array(Array::new(item(def), count))
}

/// Python `Dynamic(types)`
fn dynamic(types: &[VarType]) -> Variable {
    Variable::Dynamic(Dynamic::new(types.to_vec(), -1))
}

/// Python `Dynamic(types, count=count)`
fn dynamic_count(types: &[VarType], count: i64) -> Variable {
    Variable::Dynamic(Dynamic::new(types.to_vec(), count))
}

/// Python `Dynamic(types, value)`
fn dynamic_with(types: &[VarType], value: impl Into<Value>) -> secsgem::Result<Variable> {
    let mut var = dynamic(types);
    var.set(value)?;
    Ok(var)
}

/// Python `T()` (empty variable)
fn empty(typ: VarType) -> Variable {
    typ.create(-1)
}

/// Python `T(count=count)`
fn empty_count(typ: VarType, count: i64) -> Variable {
    typ.create(count)
}

/// Python `T(value)`
fn var(typ: VarType, value: impl Into<Value>) -> Variable {
    typ.with(value).unwrap()
}

fn decoded(typ: VarType, data: &[u8]) -> Variable {
    let mut v = empty(typ);
    v.decode(data, 0).unwrap();
    v
}

macro_rules! assert_err {
    ($expr:expr, $pat:pat) => {
        match $expr {
            Err($pat) => {}
            other => panic!("expected {}, got {:?}", stringify!($pat), other),
        }
    };
}

// ---------------------------------------------------------------------------------------------------------------------
// TestSecsVar
// ---------------------------------------------------------------------------------------------------------------------

// encode_item_header is internal in the Rust port, it is tested through the encoding of a binary variable
// (format code 0o10 -> header byte 0x20 | length byte count)
fn binary_header(len: usize) -> secsgem::Result<Vec<u8>> {
    let v = var(VarType::Binary, Value::Bytes(vec![0; len]));
    let mut encoded = v.encode()?;
    let header_len = usize::from(encoded[0] & 0b11) + 1;
    encoded.truncate(header_len);
    Ok(encoded)
}

#[test]
fn secs_var_encode_item_header() {
    // two bytes
    assert_eq!(binary_header(0).unwrap(), b"\x21\x00");
    assert_eq!(binary_header(0xFF).unwrap(), b"\x21\xFF");

    // three bytes
    assert_eq!(binary_header(0x100).unwrap(), b"\x22\x01\x00");
    assert_eq!(binary_header(0xFFFF).unwrap(), b"\x22\xFF\xFF");

    // four bytes
    assert_eq!(binary_header(0x10000).unwrap(), b"\x23\x01\x00\x00");
    assert_eq!(binary_header(0xFFFFFF).unwrap(), b"\x23\xFF\xFF\xFF");

    // U4 header like in the python test
    assert_eq!(var(VarType::U4, vlist![]).encode().unwrap(), b"\xB1\x00");
}

#[test]
fn secs_var_encode_item_header_too_long() {
    // more than three length bytes worth a value
    assert_err!(binary_header(0x1000000), Error::Value(_));
}

// decode_item_header is internal in the Rust port; the decoded length is checked through the position returned by
// decoding a binary variable (binary decoding consumes `length` bytes after the header).
#[test]
fn secs_var_decode_item_header() {
    let decode_end = |data: &[u8]| empty(VarType::Binary).decode(data, 0).unwrap();

    // two bytes
    assert_eq!(decode_end(b"\x21\x00") - 2, 0);
    assert_eq!(decode_end(b"\x21\xFF") - 2, 0xFF);

    // three bytes
    assert_eq!(decode_end(b"\x22\x01\x00") - 3, 0x100);
    assert_eq!(decode_end(b"\x22\xFF\xFF") - 3, 0xFFFF);

    // four bytes
    assert_eq!(decode_end(b"\x23\x01\x00\x00") - 4, 0x10000);
    assert_eq!(decode_end(b"\x23\xFF\xFF\xFF") - 4, 0xFFFFFF);

    // U4 header like in the python test
    assert_eq!(empty(VarType::U4).decode(b"\xB1\x00", 0).unwrap(), 2);
}

#[test]
fn secs_var_decode_item_header_empty() {
    let mut secsvar = var(VarType::U4, 1337);
    assert_err!(secsvar.decode(b"", 0), Error::Value(_));
}

#[test]
fn secs_var_decode_item_header_illegal_position() {
    let mut secsvar = var(VarType::U4, 1337);
    assert_err!(secsvar.decode(b"\xB1\x00", 10), Error::Index(_));
}

#[test]
fn secs_var_decode_item_header_illegal_data() {
    let mut secsvar = var(VarType::U4, 1337);
    assert_err!(secsvar.decode(b"somerandomdata", 0), Error::Value(_));
}

// ---------------------------------------------------------------------------------------------------------------------
// TestSecsVarDynamic
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn dynamic_constructor_u4() {
    let mut secsvar = dynamic(&[VarType::U4]);
    secsvar.set(10).unwrap();
    assert_eq!(secsvar.get(), 10);
}

#[test]
fn dynamic_constructor_wrong_type() {
    let mut secsvar = dynamic(&[VarType::U4]);

    // Python `bytes` are parsed like text by the numeric types (int(b"testString") -> ValueError). The Rust
    // `Value::Bytes` has Python `bytearray` semantics (byte list) for numeric types, so the textual equivalent
    // of the python value is used here.
    assert_err!(secsvar.set("testString"), Error::Value(_));
    assert_err!(
        secsvar.set(Variable::string(b"testString").unwrap()),
        Error::Value(_)
    );
    assert_err!(dynamic_with(&[VarType::U4], "testString"), Error::Value(_));
}

#[test]
fn dynamic_constructor_wrong_length_string() {
    let mut secsvar = dynamic_count(&[VarType::String], 5);
    assert_err!(secsvar.set(b"testString"), Error::Value(_));
}

#[test]
fn dynamic_constructor_len() {
    let mut secsvar = dynamic(&[VarType::String]);
    secsvar.set(b"asdfg").unwrap();
    assert_eq!(secsvar.len(), 5);
}

#[test]
fn dynamic_constructor_set_get_u4() {
    let mut secsvar = dynamic(&[VarType::U4]);
    secsvar.set(10).unwrap();
    assert_eq!(secsvar.get(), 10);
}

#[test]
fn dynamic_constructor_set_get_string() {
    let mut secsvar = dynamic(&[VarType::String]);
    secsvar.set("testString").unwrap();
    assert_eq!(secsvar.get(), "testString");
}

#[test]
fn dynamic_encode_string() {
    let secsvar = dynamic_with(&[VarType::String], "testString").unwrap();
    assert_eq!(secsvar.encode().unwrap(), b"A\ntestString");
}

#[test]
fn dynamic_encode_u4() {
    let secsvar = dynamic_with(&[VarType::U4], 1337).unwrap();
    assert_eq!(secsvar.encode().unwrap(), b"\xB1\x04\x00\x00\x059");
}

#[test]
fn dynamic_decode_value_too_long() {
    let mut secsvar = dynamic_count(&[VarType::String], 5);
    assert_err!(secsvar.decode(b"A\ntestString", 0), Error::Value(_));
}

#[test]
fn dynamic_decode_empty_value() {
    let mut secsvar = dynamic_count(&[VarType::String], 5);
    assert_err!(secsvar.decode(b"", 0), Error::Value(_));
}

#[test]
fn dynamic_decode_wrong_type() {
    let mut secsvar = dynamic_count(&[VarType::String], 5);
    assert_err!(secsvar.decode(b"\xB1\x04\x00\x00\x059", 0), Error::Value(_));
}

#[test]
fn dynamic_decode_item_header_illegal_position() {
    let mut secsvar = dynamic_with(&[VarType::U4], 1337).unwrap();
    assert_err!(secsvar.decode(b"\xB1\x00", 10), Error::Index(_));
}

#[test]
fn dynamic_decode_item_header_illegal_data() {
    let mut secsvar = dynamic_with(&[VarType::U4], 1337).unwrap();
    assert_err!(secsvar.decode(b"somerandomdata", 0), Error::Value(_));
}

#[test]
fn dynamic_decode_with_all_types_allowed() {
    let mut secsvar = dynamic(&[]);
    secsvar.decode(b"\xB1\x04\x00\x00\x059", 0).unwrap();
    assert_eq!(secsvar.item(0).unwrap(), 1337);
}

#[test]
fn dynamic_decode_array() {
    let mut secsvar = dynamic(&[VarType::Array]);
    let mut encodevar = Variable::Array(Array::new(
        DataFormat::item(ItemSpec::fixed("DATA", VarType::U4, -1)),
        -1,
    ));
    encodevar.append(1337).unwrap();
    encodevar.append(1338).unwrap();

    secsvar.decode(&encodevar.encode().unwrap(), 0).unwrap();

    assert_eq!(*secsvar.at(0).unwrap(), 1337);
    assert_eq!(*secsvar.at(1).unwrap(), 1338);
    assert_eq!(secsvar.item(0).unwrap(), 1337);
    assert_eq!(secsvar.item(1).unwrap(), 1338);
}

fn dynamic_decode_roundtrip(typ: VarType, value: Value) {
    let mut secsvar = dynamic(&[typ]);
    let encodevar = typ.with(value.clone()).unwrap();

    secsvar.decode(&encodevar.encode().unwrap(), 0).unwrap();

    assert_eq!(secsvar.get(), value);
}

#[test]
fn dynamic_decode_binary() {
    dynamic_decode_roundtrip(VarType::Binary, Value::bytes(b"testBinary"));
}

#[test]
fn dynamic_decode_boolean() {
    dynamic_decode_roundtrip(VarType::Boolean, Value::Bool(true));
}

#[test]
fn dynamic_decode_string() {
    dynamic_decode_roundtrip(VarType::String, Value::from("testString"));
}

#[test]
fn dynamic_decode_i8() {
    dynamic_decode_roundtrip(VarType::I8, Value::Int(1337));
}

#[test]
fn dynamic_decode_i1() {
    dynamic_decode_roundtrip(VarType::I1, Value::Int(13));
}

#[test]
fn dynamic_decode_i2() {
    dynamic_decode_roundtrip(VarType::I2, Value::Int(1337));
}

#[test]
fn dynamic_decode_i4() {
    dynamic_decode_roundtrip(VarType::I4, Value::Int(1337));
}

#[test]
fn dynamic_decode_f8() {
    dynamic_decode_roundtrip(VarType::F8, Value::Float(1337.1));
}

#[test]
fn dynamic_decode_f4() {
    dynamic_decode_roundtrip(VarType::F4, Value::Float(1337.0));
}

#[test]
fn dynamic_decode_u8() {
    dynamic_decode_roundtrip(VarType::U8, Value::Int(1337));
}

#[test]
fn dynamic_decode_u1() {
    dynamic_decode_roundtrip(VarType::U1, Value::Int(13));
}

#[test]
fn dynamic_decode_u2() {
    dynamic_decode_roundtrip(VarType::U2, Value::Int(1337));
}

#[test]
fn dynamic_decode_u4() {
    dynamic_decode_roundtrip(VarType::U4, Value::Int(1337));
}

#[test]
fn dynamic_list_of_same_type() {
    let mut secsvar = dynamic(&[VarType::U1, VarType::U2, VarType::U4, VarType::U8]);
    secsvar.set(vlist![1, 2, 3, 4, 65536]).unwrap();
    assert_eq!(secsvar.get(), vlist![1, 2, 3, 4, 65536]);
}

#[test]
fn dynamic_list_items_over_max() {
    let mut secsvar = dynamic(&[VarType::U1]);
    assert_err!(secsvar.set(vlist![1, 2, 3, 4, 65536]), Error::Value(_));
}

#[test]
fn dynamic_list_items_over_max_diff_type() {
    let mut secsvar = dynamic(&[VarType::U1]);
    assert_err!(secsvar.set(vlist![1, 2, 3, 4, "65536"]), Error::Value(_));
}

#[test]
fn dynamic_list_items_diff_type() {
    let mut secsvar = dynamic(&[VarType::U1, VarType::U2, VarType::U4, VarType::U8]);
    secsvar.set(vlist![1, 2, 3, 4, "65536"]).unwrap();
    assert_eq!(secsvar.get(), vlist![1, 2, 3, 4, 65536]);
}

#[test]
fn dynamic_get_none_value() {
    let secsvar = dynamic(&[VarType::U1, VarType::U2, VarType::U4, VarType::U8]);
    assert!(secsvar.get().is_none());
}

#[test]
fn dynamic_equality_secs_var_dynamic() {
    let secsvar = dynamic_with(&[VarType::U1], 1).unwrap();
    let secsvar1 = dynamic_with(&[VarType::U1], 1).unwrap();
    assert_eq!(secsvar, secsvar1);
}

#[test]
fn dynamic_equality_secs_var() {
    let secsvar = dynamic_with(&[VarType::U1], 1).unwrap();
    let secsvar1 = var(VarType::U1, 1);
    assert_eq!(secsvar, secsvar1);
}

#[test]
fn dynamic_equality_var() {
    let secsvar = dynamic_with(&[VarType::U1], 1).unwrap();
    assert_eq!(secsvar, 1);
}

#[test]
fn dynamic_equality_list() {
    let secsvar = dynamic_with(&[VarType::U1], 1).unwrap();
    assert_eq!(secsvar, vlist![1]);
}

#[test]
fn dynamic_get_item() {
    let secsvar = dynamic_with(&[VarType::U1], 1).unwrap();
    assert_eq!(secsvar.item(0).unwrap(), 1);
}

#[test]
fn dynamic_set_item() {
    let mut secsvar = dynamic_with(&[VarType::U1], 1).unwrap();

    let Variable::Dynamic(d) = &mut secsvar else {
        panic!("dynamic expected")
    };
    let Some(Variable::Number(n)) = d.value_mut() else {
        panic!("number expected")
    };
    n.set_item(0, 2).unwrap();

    assert_eq!(secsvar.item(0).unwrap(), 2);
}

#[test]
fn dynamic_all_types_allowed() {
    let secsvar = dynamic_with(&[], 1).unwrap();
    assert_eq!(secsvar.item(0).unwrap(), 1);
}

#[test]
fn dynamic_set_derived_item() {
    use VarType::*;
    let mut secsvar = dynamic(&[U1, U2, U4, U8, I1, I2, I4, I8, String]);
    secsvar.set(SVID::with(10).unwrap()).unwrap();
    assert_eq!(secsvar, 10);
}

#[test]
fn dynamic_set_derived_unsupported_item() {
    use VarType::*;
    let mut secsvar = dynamic(&[U1, U2, U4, U8, I1, I2, I4, I8]);
    assert_err!(secsvar.set(SVID::with("asdfg").unwrap()), Error::Value(_));
}

// ---------------------------------------------------------------------------------------------------------------------
// TestSecsVarList
// ---------------------------------------------------------------------------------------------------------------------

fn assert_mdln_softrev(secsvar: &Variable, mdln: &str, softrev: &str) {
    assert_eq!(secsvar.field("MDLN").unwrap().get(), mdln);
    assert_eq!(secsvar.at(0).unwrap().get(), mdln);
    assert_eq!(secsvar.field("SOFTREV").unwrap().get(), softrev);
    assert_eq!(secsvar.at(1).unwrap().get(), softrev);
}

#[test]
fn list_constructor() {
    let secsvar = mdln_softrev();
    assert_mdln_softrev(&secsvar, "MDLN", "SOFTREV");
}

#[test]
fn list_constructor_without_defaults() {
    let mut secsvar = list_of(&[&MDLN::DEF, &SOFTREV::DEF]);

    secsvar.field_mut("MDLN").unwrap().set("MDLN").unwrap();
    secsvar
        .field_mut("SOFTREV")
        .unwrap()
        .set("SOFTREV")
        .unwrap();

    assert_mdln_softrev(&secsvar, "MDLN", "SOFTREV");
}

#[test]
fn list_constructor_illegal_value() {
    assert_err!(
        list_with(&[&OBJACK::DEF, &SOFTREV::DEF], vlist!["MDLN", "SOFTREV"]),
        Error::Value(_)
    );
}

#[test]
fn list_attribute_setter_matching_secs_var() {
    let mut secsvar = mdln_softrev();
    secsvar
        .set_field("MDLN", Variable::string("NLDM").unwrap())
        .unwrap();
    assert_mdln_softrev(&secsvar, "NLDM", "SOFTREV");
}

#[test]
fn list_attribute_setter_illegal_secs_var() {
    let mut secsvar = objack_softrev();
    assert_err!(
        secsvar.set_field("OBJACK", Variable::string("NLDM").unwrap()),
        Error::Type(_)
    );
}

#[test]
fn list_attribute_setter_matching_value() {
    let mut secsvar = mdln_softrev();
    secsvar.set_field("MDLN", "NLDM").unwrap();
    assert_mdln_softrev(&secsvar, "NLDM", "SOFTREV");
}

#[test]
fn list_attribute_setter_illegal_value() {
    let mut secsvar = objack_softrev();
    assert_err!(secsvar.set_field("OBJACK", "NLDM"), Error::Value(_));
}

#[test]
fn list_attribute_getter_unknown() {
    // Python AttributeError -> no such field
    let secsvar = mdln_softrev();
    assert!(secsvar.field("ASDF").is_none());
}

#[test]
fn list_attribute_setter_unknown() {
    // Python AttributeError -> Key error
    let mut secsvar = mdln_softrev();
    assert_err!(
        secsvar.set_field("ASDF", Variable::string("NLDM").unwrap()),
        Error::Key(_)
    );
}

#[test]
fn list_item_setter_matching_secs_var() {
    let mut secsvar = mdln_softrev();
    secsvar
        .field_mut("MDLN")
        .unwrap()
        .set(Variable::string("NLDM").unwrap())
        .unwrap();
    assert_mdln_softrev(&secsvar, "NLDM", "SOFTREV");

    let expected = Variable::string("NLDM").unwrap();
    assert_eq!(*secsvar.field("MDLN").unwrap(), expected);
    assert_eq!(*secsvar.at(0).unwrap(), expected);
}

#[test]
fn list_item_setter_illegal_secs_var() {
    let mut secsvar = objack_softrev();
    assert_err!(
        secsvar
            .field_mut("OBJACK")
            .unwrap()
            .set(Variable::string("NLDM").unwrap()),
        Error::Type(_)
    );
}

#[test]
fn list_item_setter_matching_value() {
    let mut secsvar = mdln_softrev();
    secsvar.field_mut("MDLN").unwrap().set("NLDM").unwrap();
    assert_mdln_softrev(&secsvar, "NLDM", "SOFTREV");
}

#[test]
fn list_item_setter_illegal_value() {
    let mut secsvar = objack_softrev();
    assert_err!(
        secsvar.field_mut("OBJACK").unwrap().set("NLDM"),
        Error::Value(_)
    );
}

#[test]
fn list_item_getter_unknown() {
    // Python KeyError -> None
    let secsvar = mdln_softrev();
    assert!(secsvar.field("ASDF").is_none());
}

#[test]
fn list_item_setter_unknown() {
    let mut secsvar = mdln_softrev();
    assert!(secsvar.field_mut("ASDF").is_none());
    assert_err!(
        secsvar.set_field("ASDF", Variable::string("NLDM").unwrap()),
        Error::Key(_)
    );
}

#[test]
fn list_index_setter_matching_secs_var() {
    let mut secsvar = mdln_softrev();
    secsvar
        .at_mut(0)
        .unwrap()
        .set(Variable::string("NLDM").unwrap())
        .unwrap();
    assert_mdln_softrev(&secsvar, "NLDM", "SOFTREV");
}

#[test]
fn list_index_setter_illegal_secs_var() {
    let mut secsvar = objack_softrev();
    assert_err!(
        secsvar
            .at_mut(0)
            .unwrap()
            .set(Variable::string("NLDM").unwrap()),
        Error::Type(_)
    );
}

#[test]
fn list_index_setter_matching_value() {
    let mut secsvar = mdln_softrev();
    secsvar.at_mut(0).unwrap().set("NLDM").unwrap();
    assert_mdln_softrev(&secsvar, "NLDM", "SOFTREV");
}

#[test]
fn list_index_setter_illegal_value() {
    let mut secsvar = objack_softrev();
    assert_err!(secsvar.at_mut(0).unwrap().set("NLDM"), Error::Value(_));
}

#[test]
fn list_index_getter_unknown() {
    // Python IndexError -> None
    let secsvar = mdln_softrev();
    assert!(secsvar.at(3).is_none());
}

#[test]
fn list_index_setter_unknown() {
    // Python IndexError -> None
    let mut secsvar = mdln_softrev();
    assert!(secsvar.at_mut(3).is_none());
}

#[test]
fn list_iteration() {
    let secsvar = list_with(&[&MDLN::DEF, &SOFTREV::DEF], vlist!["MDLN1", "SOFTREV1"]).unwrap();

    let Variable::List(list) = &secsvar else {
        panic!("list expected")
    };
    assert_eq!(list.names().len(), 2);
    for key in list.names() {
        assert!(["MDLN", "SOFTREV"].contains(&key.as_str()));
        let value = secsvar.field(key).unwrap().get();
        assert!(value == "MDLN1" || value == "SOFTREV1");
    }

    assert_eq!(secsvar.children().count(), 2);
}

#[test]
fn list_repr() {
    let secsvar = list_with(&[&MDLN::DEF, &SOFTREV::DEF], vlist!["MDLN1", "SOFTREV1"]).unwrap();
    assert_eq!(
        secsvar.to_string(),
        "<L [2]\n  <A \"MDLN1\">\n  <A \"SOFTREV1\">\n\n>"
    );
}

#[test]
fn list_empty_repr() {
    assert_eq!(list_of(&[]).to_string(), "<L>");
}

#[test]
fn list_len() {
    let secsvar = list_with(&[&MDLN::DEF, &SOFTREV::DEF], vlist!["MDLN1", "SOFTREV1"]).unwrap();
    assert_eq!(secsvar.len(), 2);
}

#[test]
fn list_setting_list_to_small() {
    let mut secsvar = list_of(&[&MDLN::DEF, &SOFTREV::DEF]);
    secsvar.set(vlist!["MDLN"]).unwrap();
}

#[test]
fn list_setting_list_matching_length() {
    let mut secsvar = list_of(&[&MDLN::DEF, &SOFTREV::DEF]);
    secsvar.set(vlist!["MDLN", "SOFTREV"]).unwrap();
}

#[test]
fn list_setting_list_to_big() {
    let mut secsvar = list_of(&[&MDLN::DEF, &SOFTREV::DEF]);
    assert_err!(
        secsvar.set(vlist!["MDLN", "SOFTREV", "MDLN2"]),
        Error::Value(_)
    );
}

#[test]
fn list_setting_invalid_value() {
    let mut secsvar = list_of(&[&MDLN::DEF, &SOFTREV::DEF]);
    assert_err!(secsvar.set("MDLN"), Error::Type(_));
}

#[test]
fn list_getting_list() {
    let secsvar = list_with(&[&MDLN::DEF, &SOFTREV::DEF], vlist!["MDLN1", "SOFTREV1"]).unwrap();

    let value = secsvar.get();

    assert_eq!(*value.get("MDLN").unwrap(), "MDLN1");
    assert_eq!(*value.get("SOFTREV").unwrap(), "SOFTREV1");
}

#[test]
fn list_encode() {
    let secsvar = list_with(&[&MDLN::DEF, &SOFTREV::DEF], vlist!["MDLN1", "SOFTREV1"]).unwrap();
    assert_eq!(
        secsvar.encode().unwrap(),
        b"\x01\x02A\x05MDLN1A\x08SOFTREV1"
    );
}

#[test]
fn list_decode() {
    let mut secsvar = list_with(&[&MDLN::DEF, &SOFTREV::DEF], vlist!["MDLN1", "SOFTREV1"]).unwrap();

    secsvar.set_field("MDLN", "").unwrap();
    secsvar.set_field("SOFTREV", "").unwrap();

    assert_eq!(*secsvar.field("MDLN").unwrap(), "");
    assert_eq!(*secsvar.field("SOFTREV").unwrap(), "");

    secsvar
        .decode(b"\x01\x02A\x05MDLN1A\x08SOFTREV1", 0)
        .unwrap();

    assert_eq!(*secsvar.field("MDLN").unwrap(), "MDLN1");
    assert_eq!(*secsvar.field("SOFTREV").unwrap(), "SOFTREV1");
}

// ---------------------------------------------------------------------------------------------------------------------
// TestSecsVarArray
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn array_constructor() {
    let secsvar = array_with(&MDLN::DEF, vlist!["MDLN1", "MDLN2"]).unwrap();
    assert_eq!(*secsvar.at(0).unwrap(), "MDLN1");
    assert_eq!(*secsvar.at(1).unwrap(), "MDLN2");
}

#[test]
fn array_constructor_illegal_value() {
    assert_err!(
        array_with(&OBJACK::DEF, vlist!["MDLN1", "MDLN2"]),
        Error::Value(_)
    );
}

#[test]
fn array_item_setter_matching_secs_var() {
    let mut secsvar = array_with(&MDLN::DEF, vlist!["MDLN", "SOFTREV"]).unwrap();
    secsvar
        .at_mut(0)
        .unwrap()
        .set(Variable::string("NLDM").unwrap())
        .unwrap();
    assert_eq!(secsvar.at(0).unwrap().get(), "NLDM");
}

#[test]
fn array_item_setter_illegal_secs_var() {
    let mut secsvar = array_with(&OBJACK::DEF, vlist![0, 1]).unwrap();
    assert_err!(
        secsvar
            .at_mut(0)
            .unwrap()
            .set(Variable::string("NLDM").unwrap()),
        Error::Type(_)
    );
}

#[test]
fn array_item_setter_matching_value() {
    let mut secsvar = array_with(&MDLN::DEF, vlist!["MDLN", "SOFTREV"]).unwrap();
    secsvar.at_mut(0).unwrap().set("NLDM").unwrap();
    assert_eq!(secsvar.at(0).unwrap().get(), "NLDM");
}

#[test]
fn array_item_setter_illegal_value() {
    let mut secsvar = array_with(&OBJACK::DEF, vlist![0, 1]).unwrap();
    assert_err!(secsvar.at_mut(0).unwrap().set("NLDM"), Error::Value(_));
}

#[test]
fn array_item_getter_unknown() {
    // Python IndexError -> None
    let secsvar = array_with(&MDLN::DEF, vlist!["MDLN", "SOFTREV"]).unwrap();
    assert!(secsvar.at(3).is_none());
}

#[test]
fn array_item_setter_unknown() {
    // Python IndexError -> None
    let mut secsvar = array_with(&MDLN::DEF, vlist!["MDLN", "SOFTREV"]).unwrap();
    assert!(secsvar.at_mut(3).is_none());
}

#[test]
fn array_iteration() {
    let secsvar = array_with(&MDLN::DEF, vlist!["MDLN1", "MDLN2"]).unwrap();

    assert_eq!(secsvar.children().count(), 2);
    for value in secsvar.children() {
        assert!(*value == "MDLN1" || *value == "MDLN2");
    }
}

#[test]
fn array_setting_list_to_small() {
    let mut secsvar = array_count(&MDLN::DEF, 2);
    assert_err!(secsvar.set(vlist!["MDLN"]), Error::Value(_));
}

#[test]
fn array_setting_list_matching_length() {
    let mut secsvar = array_count(&MDLN::DEF, 2);
    secsvar.set(vlist!["MDLN", "SOFTREV"]).unwrap();
}

#[test]
fn array_setting_list_to_big() {
    let mut secsvar = array_count(&MDLN::DEF, 2);
    assert_err!(
        secsvar.set(vlist!["MDLN", "SOFTREV", "MDLN2"]),
        Error::Value(_)
    );
}

#[test]
fn array_setting_invalid_value() {
    let mut secsvar = array_count(&MDLN::DEF, 2);
    assert_err!(secsvar.set("MDLN"), Error::Type(_));
}

#[test]
fn array_getting_list() {
    let secsvar = array_with(&MDLN::DEF, vlist!["MDLN1", "SOFTREV1"]).unwrap();

    let value = secsvar.get();

    assert_eq!(*value.at(0).unwrap(), "MDLN1");
    assert_eq!(*value.at(1).unwrap(), "SOFTREV1");
}

#[test]
fn array_encode() {
    let secsvar = array_with(&MDLN::DEF, vlist!["MDLN1", "SOFTREV1"]).unwrap();
    assert_eq!(
        secsvar.encode().unwrap(),
        b"\x01\x02A\x05MDLN1A\x08SOFTREV1"
    );
}

#[test]
fn array_decode() {
    let mut secsvar = array_with(&MDLN::DEF, vlist!["MDLN1", "SOFTREV1"]).unwrap();

    secsvar.at_mut(0).unwrap().set("").unwrap();
    secsvar.at_mut(1).unwrap().set("").unwrap();

    assert_eq!(*secsvar.at(0).unwrap(), "");
    assert_eq!(*secsvar.at(1).unwrap(), "");

    secsvar
        .decode(b"\x01\x02A\x05MDLN1A\x08SOFTREV1", 0)
        .unwrap();

    assert_eq!(*secsvar.at(0).unwrap(), "MDLN1");
    assert_eq!(*secsvar.at(1).unwrap(), "SOFTREV1");
    assert_eq!(secsvar.len(), 2);
}

// ---------------------------------------------------------------------------------------------------------------------
// TestSecsVarBinary
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn binary_equality_secs_var_dynamic() {
    let secsvar = var(VarType::Binary, 13);
    let secsvar1 = dynamic_with(&[VarType::Binary], 13).unwrap();
    assert_eq!(secsvar, secsvar1);
}

#[test]
fn binary_equality_secs_var() {
    assert_eq!(var(VarType::Binary, 13), var(VarType::Binary, 13));
}

#[test]
fn binary_equality_var() {
    let secsvar = var(VarType::Binary, 13);
    assert_eq!(secsvar, Value::bytes(b"\x0d"));
}

#[test]
fn binary_repr() {
    assert_eq!(var(VarType::Binary, 13).to_string(), "<B 0xd>");
}

#[test]
fn binary_empty_repr() {
    assert_eq!(var(VarType::Binary, vlist![]).to_string(), "<B>");
}

#[test]
fn binary_none_repr() {
    assert_eq!(var(VarType::Binary, Value::None).to_string(), "<B>");
}

#[test]
fn binary_setting_none() {
    let mut secsvar = empty(VarType::Binary);
    secsvar.set(Value::None).unwrap();
}

#[test]
fn binary_getting_uninitialized() {
    let secsvar = empty(VarType::Binary);
    assert_eq!(secsvar.get(), Value::bytes(b""));
}

#[test]
fn binary_encode_empty() {
    assert_eq!(var(VarType::Binary, "").encode().unwrap(), b"!\x00");
}

#[test]
fn binary_encode_single() {
    assert_eq!(var(VarType::Binary, 13).encode().unwrap(), b"!\x01\r");
}

#[test]
fn binary_encode_multi() {
    assert_eq!(
        var(VarType::Binary, b"\x01\x0b\x19").encode().unwrap(),
        b"!\x03\x01\x0b\x19"
    );
}

#[test]
fn binary_decode_empty() {
    assert_eq!(decoded(VarType::Binary, b"!\x00").get(), Value::bytes(b""));
}

#[test]
fn binary_decode_single() {
    assert_eq!(decoded(VarType::Binary, b"!\x01\r").get(), 13);
}

#[test]
fn binary_decode_multi() {
    assert_eq!(
        decoded(VarType::Binary, b"!\x03\x01\x0b\x19").get(),
        Value::bytes(b"\x01\x0b\x19")
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// TestSecsVarBoolean
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn boolean_equality_secs_var_dynamic() {
    let secsvar = var(VarType::Boolean, true);
    let secsvar1 = dynamic_with(&[VarType::Boolean], true).unwrap();
    assert_eq!(secsvar, secsvar1);
}

#[test]
fn boolean_equality_secs_var() {
    assert_eq!(var(VarType::Boolean, true), var(VarType::Boolean, true));
}

#[test]
fn boolean_equality_var() {
    assert_eq!(var(VarType::Boolean, true), true);
}

#[test]
fn boolean_equality_list() {
    let secsvar = var(VarType::Boolean, vlist![true, false, true]);
    assert_eq!(secsvar, vlist![true, false, true]);
}

#[test]
fn boolean_repr() {
    assert_eq!(var(VarType::Boolean, true).to_string(), "<BOOLEAN True >");
}

#[test]
fn boolean_empty_repr() {
    assert_eq!(var(VarType::Boolean, vlist![]).to_string(), "<BOOLEAN>");
}

#[test]
fn boolean_getting_item() {
    let secsvar = var(VarType::Boolean, vlist![true, false, true]);
    assert_eq!(secsvar.item(0).unwrap(), true);
}

#[test]
fn boolean_setting_item() {
    let mut secsvar = var(VarType::Boolean, vlist![true, false, true]);

    let Variable::Boolean(b) = &mut secsvar else {
        panic!("boolean expected")
    };
    b.set_item(0, false).unwrap();

    assert_eq!(secsvar.item(0).unwrap(), false);
}

#[test]
fn boolean_getting_uninitialized() {
    assert_eq!(empty(VarType::Boolean).get(), vlist![]);
}

#[test]
fn boolean_encode_empty() {
    assert_eq!(var(VarType::Boolean, vlist![]).encode().unwrap(), b"%\x00");
}

#[test]
fn boolean_encode_single() {
    assert_eq!(var(VarType::Boolean, true).encode().unwrap(), b"%\x01\x01");
}

#[test]
fn boolean_encode_multi() {
    assert_eq!(
        var(VarType::Boolean, vlist![true, true, false])
            .encode()
            .unwrap(),
        b"%\x03\x01\x01\x00"
    );
}

#[test]
fn boolean_decode_empty() {
    assert_eq!(decoded(VarType::Boolean, b"%\x00").get(), vlist![]);
}

#[test]
fn boolean_decode_single() {
    assert_eq!(decoded(VarType::Boolean, b"%\x01\x01").get(), true);
}

#[test]
fn boolean_decode_multi() {
    assert_eq!(
        decoded(VarType::Boolean, b"%\x03\x01\x01\x00").get(),
        vlist![true, true, false]
    );
}

#[test]
fn boolean_len() {
    assert_eq!(var(VarType::Boolean, vlist![true, false, true]).len(), 3);
}

// ---------------------------------------------------------------------------------------------------------------------
// TestSecsVarString / TestSecsVarJIS8 (shared implementation)
// ---------------------------------------------------------------------------------------------------------------------

macro_rules! text_tests {
    ($modname:ident, $typ:expr, $code:literal) => {
        mod $modname {
            use super::*;

            fn h(data: &[u8]) -> Vec<u8> {
                let mut result = vec![$code];
                result.extend_from_slice(data);
                result
            }

            #[test]
            fn constructor_wrong_length_string() {
                let mut secsvar = empty_count($typ, 5);
                assert_err!(secsvar.set("testString"), Error::Value(_));
            }

            #[test]
            fn constructor_converts_none_to_empty_string() {
                let secsvar = var($typ, Value::None);
                assert_eq!(secsvar.get(), "");
            }

            #[test]
            fn set_none_not_allowed() {
                let mut secsvar = empty_count($typ, 5);
                assert_err!(secsvar.set(Value::None), Error::Value(_));
            }

            #[test]
            fn set_with_illegal_type() {
                let mut secsvar = empty($typ);
                assert_err!(
                    secsvar.set(Variable::boolean(true).unwrap()),
                    Error::Type(_)
                );
            }

            #[test]
            fn decode_string() {
                assert_eq!(decoded($typ, &h(b"\ntestString")).get(), "testString");
            }

            #[test]
            fn encode_empty_string() {
                assert_eq!(var($typ, "").encode().unwrap(), h(b"\0"));
            }

            #[test]
            fn decode_empty_string() {
                assert_eq!(decoded($typ, &h(b"\0")).get(), "");
            }

            #[test]
            fn equality_secs_var_dynamic() {
                let secsvar = var($typ, "TEST123");
                let secsvar1 = dynamic_with(&[$typ], "TEST123").unwrap();
                assert_eq!(secsvar, secsvar1);
            }

            #[test]
            fn equality_secs_var() {
                assert_eq!(var($typ, "TEST123"), var($typ, "TEST123"));
            }

            #[test]
            fn equality_var() {
                assert_eq!(var($typ, "TEST123"), "TEST123");
            }

            #[test]
            fn repr() {
                let code = $typ.text_code();
                assert_eq!(
                    var($typ, "TEST123\x01\x02\x03TEST123\x01\x02\x03").to_string(),
                    format!("<{code} \"TEST123\" 0x1 0x2 0x3 \"TEST123\" 0x1 0x2 0x3>")
                );
            }

            #[test]
            fn encode_empty() {
                assert_eq!(var($typ, "").encode().unwrap(), h(b"\x00"));
            }

            #[test]
            fn encode_single() {
                assert_eq!(var($typ, "a").encode().unwrap(), h(b"\x01a"));
            }

            #[test]
            fn encode_multi() {
                assert_eq!(var($typ, "asdfg").encode().unwrap(), h(b"\x05asdfg"));
            }

            #[test]
            fn decode_empty() {
                assert_eq!(decoded($typ, &h(b"\x00")).get(), "");
            }

            #[test]
            fn decode_single() {
                assert_eq!(decoded($typ, &h(b"\x01a")).get(), "a");
            }

            #[test]
            fn decode_multi() {
                assert_eq!(decoded($typ, &h(b"\x05asdfg")).get(), "asdfg");
            }
        }
    };
}

text_tests!(string, VarType::String, b'A');
text_tests!(jis8, VarType::Jis8, b'E');

#[test]
fn string_encode_string() {
    assert_eq!(
        var(VarType::String, "testString").encode().unwrap(),
        b"A\ntestString"
    );
}

#[test]
fn string_decode_string_non_printing() {
    assert_eq!(
        decoded(VarType::String, b"A\ntestStrin\xc2").get(),
        "testStrin\u{c2}"
    );
}

#[test]
fn jis8_encode_string() {
    assert_eq!(
        var(VarType::Jis8, "testString\u{a5}").encode().unwrap(),
        b"E\x0btestString\\"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Numeric types
// ---------------------------------------------------------------------------------------------------------------------

/// Common tests of the numeric classes (testEqualitySecsVarDynamic, testEqualitySecsVar, testEqualityVar,
/// testEncodeEmpty/Single/Multi, testDecodeEmpty/Single/Multi).
macro_rules! number_tests {
    ($modname:ident, $typ:expr, $value:expr, multi: [$($m:expr),*], empty: $empty:expr, single: $single:expr, multi_enc: $multi:expr) => {
        mod $modname {
            use super::*;

            #[test]
            fn equality_secs_var_dynamic() {
                let secsvar = var($typ, $value);
                let secsvar1 = dynamic_with(&[$typ], $value).unwrap();
                assert_eq!(secsvar, secsvar1);
            }

            #[test]
            fn equality_secs_var() {
                assert_eq!(var($typ, $value), var($typ, $value));
            }

            #[test]
            fn equality_var() {
                assert_eq!(var($typ, $value), $value);
            }

            #[test]
            fn encode_empty() {
                assert_eq!(var($typ, vlist![]).encode().unwrap(), $empty);
            }

            #[test]
            fn encode_single() {
                assert_eq!(var($typ, 123).encode().unwrap(), $single);
            }

            #[test]
            fn encode_multi() {
                assert_eq!(var($typ, vlist![$($m),*]).encode().unwrap(), $multi);
            }

            #[test]
            fn decode_empty() {
                assert_eq!(decoded($typ, $empty).get(), vlist![]);
            }

            #[test]
            fn decode_single() {
                assert_eq!(decoded($typ, $single).get(), 123);
            }

            #[test]
            fn decode_multi() {
                assert_eq!(decoded($typ, $multi).get(), vlist![$($m),*]);
            }
        }
    };
}

number_tests!(i8, VarType::I8, 17,
    multi: [123, 234, -345],
    empty: b"a\x00",
    single: b"a\x08\x00\x00\x00\x00\x00\x00\x00{",
    multi_enc: b"a\x18\x00\x00\x00\x00\x00\x00\x00{\x00\x00\x00\x00\x00\x00\x00\xea\xff\xff\xff\xff\xff\xff\xfe\xa7");

number_tests!(i1, VarType::I1, 17,
    multi: [12, 23, -34],
    empty: b"e\x00",
    single: b"e\x01{",
    multi_enc: b"e\x03\x0c\x17\xde");

number_tests!(i2, VarType::I2, 17,
    multi: [123, 234, -345],
    empty: b"i\x00",
    single: b"i\x02\x00{",
    multi_enc: b"i\x06\x00{\x00\xea\xfe\xa7");

number_tests!(i4, VarType::I4, 17,
    multi: [123, 234, -345],
    empty: b"q\x00",
    single: b"q\x04\x00\x00\x00{",
    multi_enc: b"q\x0c\x00\x00\x00{\x00\x00\x00\xea\xff\xff\xfe\xa7");

number_tests!(f8, VarType::F8, 12.3,
    multi: [123, 234, -345],
    empty: b"\x81\x00",
    single: b"\x81\x08@^\xc0\x00\x00\x00\x00\x00",
    multi_enc: b"\x81\x18@^\xc0\x00\x00\x00\x00\x00@m@\x00\x00\x00\x00\x00\xc0u\x90\x00\x00\x00\x00\x00");

number_tests!(f4, VarType::F4, 17,
    multi: [123, 234, -345],
    empty: b"\x91\x00",
    single: b"\x91\x04B\xf6\x00\x00",
    multi_enc: b"\x91\x0cB\xf6\x00\x00Cj\x00\x00\xc3\xac\x80\x00");

number_tests!(u8, VarType::U8, 17,
    multi: [123, 234, 345],
    empty: b"\xa1\x00",
    single: b"\xa1\x08\x00\x00\x00\x00\x00\x00\x00{",
    multi_enc: b"\xa1\x18\x00\x00\x00\x00\x00\x00\x00{\x00\x00\x00\x00\x00\x00\x00\xea\x00\x00\x00\x00\x00\x00\x01Y");

number_tests!(u1, VarType::U1, 17,
    multi: [12, 23, 34],
    empty: b"\xa5\x00",
    single: b"\xa5\x01{",
    multi_enc: b"\xa5\x03\x0c\x17\"");

number_tests!(u2, VarType::U2, 17,
    multi: [123, 234, 345],
    empty: b"\xa9\x00",
    single: b"\xa9\x02\x00{",
    multi_enc: b"\xa9\x06\x00{\x00\xea\x01Y");

number_tests!(u4, VarType::U4, 17,
    multi: [123, 234, 345],
    empty: b"\xb1\x00",
    single: b"\xb1\x04\x00\x00\x00{",
    multi_enc: b"\xb1\x0c\x00\x00\x00{\x00\x00\x00\xea\x00\x00\x01Y");

// TestSecsVarI8 extra tests

#[test]
fn i8_repr() {
    assert_eq!(var(VarType::I8, 8).to_string(), "<I8 8 >");
}

#[test]
fn i8_empty_repr() {
    assert_eq!(var(VarType::I8, vlist![]).to_string(), "<I8>");
}

#[test]
fn i8_equality_list() {
    // the python test uses U8 here
    let secsvar = var(VarType::U8, vlist![1, 2, 3]);
    assert_eq!(secsvar, vlist![1, 2, 3]);
}

#[test]
fn i8_getting_uninitialized() {
    assert_eq!(empty(VarType::I8).get(), vlist![]);
}

#[test]
fn i8_encode() {
    assert_eq!(
        var(VarType::I8, 1337).encode().unwrap(),
        b"a\x08\x00\x00\x00\x00\x00\x00\x059"
    );
}

#[test]
fn i8_wrong_length_decode() {
    let mut secsvar = var(VarType::I8, 0);
    assert_err!(
        secsvar.decode(b"a\x08\x00\x00\x00\x00\x00\x00", 0),
        Error::Value(_)
    );
}

#[test]
fn i8_len() {
    assert_eq!(var(VarType::I8, vlist![1, 2, 3]).len(), 3);
}
