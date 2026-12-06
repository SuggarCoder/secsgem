//! Port of tests/test_secs_sfdl_tokenizer.py

use std::sync::Arc;

use secsgem::secs::data_items::DataItems;
use secsgem::secs::sfdl::{self, SfdlTokenizer};
use secsgem::secs::{FunctionDef, StreamFunction};
use secsgem::{vdict, vlist, Error};

fn check_tokens(source: &str, expected: &[(&str, i64, i64)]) {
    let mut tokenizer = SfdlTokenizer::new(source, DataItems::predefined()).unwrap();
    println!("{tokenizer:?}");

    for (value, line, col) in expected {
        let token = tokenizer.tokens_mut().next().expect("token");
        assert_eq!(token.value, *value);
        assert_eq!(token.location.line, *line);
        assert_eq!(token.location.column, *col);
    }
}

// TestSFDLTokenizer

#[test]
fn compact_source() {
    let source = "< L SAMPLE_NAME <L <DVNAME> <DVVAL> >>";

    check_tokens(
        source,
        &[
            ("<", 1, 1),
            ("L", 1, 3),
            ("SAMPLE_NAME", 1, 5),
            ("<", 1, 17),
            ("L", 1, 18),
            ("<", 1, 20),
            ("DVNAME", 1, 21),
            (">", 1, 27),
            ("<", 1, 29),
            ("DVVAL", 1, 30),
            (">", 1, 35),
            (">", 1, 37),
            (">", 1, 38),
        ],
    );
}

const MULTILINE_EXPECTED: &[(&str, i64, i64)] = &[
    ("<", 1, 1),
    ("L", 1, 3),
    ("SAMPLE_NAME", 1, 5),
    ("<", 2, 4),
    ("L", 2, 5),
    ("<", 3, 8),
    ("DVNAME", 3, 9),
    (">", 3, 15),
    ("<", 4, 8),
    ("DVVAL", 4, 10),
    (">", 4, 16),
    (">", 5, 4),
    (">", 6, 1),
];

#[test]
fn multiline_source() {
    let source = "< L SAMPLE_NAME
    <L
        <DVNAME>
        < DVVAL >
    >
>";

    check_tokens(source, MULTILINE_EXPECTED);
}

#[test]
fn source_with_comment() {
    let source = "< L SAMPLE_NAME
    <L # comment1
        <DVNAME>  # comment2
        < DVVAL >  # comment 3 until eol
    >
>";

    check_tokens(source, MULTILINE_EXPECTED);
}

#[test]
fn empty_source() {
    let err = SfdlTokenizer::new("", DataItems::predefined()).unwrap_err();

    assert_eq!(err.to_string(), "\n\n^-- Opening tag '<' expected");
}

// TestSFDLFunction

fn dummy_def(stream: u8, function: u8, sfdl: &str) -> secsgem::Result<FunctionDef> {
    Ok(FunctionDef::from_sfdl(stream, function, sfdl)?
        .with_direction(true, false)
        .with_reply(false, false)
        .with_multi_block(true))
}

/// Parse `sfdl` into a function definition, expecting a parse error with `message`.
fn assert_parse_error(sfdl: &str, message: &str) {
    let err = sfdl::parse(sfdl, DataItems::predefined()).unwrap_err();
    assert_eq!(err.to_string(), message);

    match dummy_def(1, 1, sfdl) {
        Err(Error::Parse(msg)) => assert_eq!(msg, message),
        other => panic!("expected parse error, got {other:?}"),
    }
}

#[test]
fn sfdl_function() {
    let def = Arc::new(
        dummy_def(
            2,
            30,
            "
                < L
                    < L
                        < ECID >
                        < ECNAME >
                        < ECMIN >
                        < ECMAX >
                        < ECDEF >
                        < UNITS >
                    >
                >
            ",
        )
        .unwrap(),
    );

    let function = StreamFunction::with(
        def.clone(),
        vlist![
            vlist![1, "NAME", 0, 10, 5, "mm"],
            vlist![2, "NEWNAME", 10, 20, 15, "qm"]
        ],
    )
    .unwrap();

    let f0 = function.at(0).unwrap();
    assert!(*f0.field("ECID").unwrap() == 1);
    assert!(*f0.field("ECNAME").unwrap() == "NAME");
    assert!(*f0.field("ECMIN").unwrap() == 0);
    assert!(*f0.field("ECMAX").unwrap() == 10);
    assert!(*f0.field("ECDEF").unwrap() == 5);
    assert!(*f0.field("UNITS").unwrap() == "mm");
    let f1 = function.at(1).unwrap();
    assert!(*f1.field("ECID").unwrap() == 2);
    assert!(*f1.field("ECNAME").unwrap() == "NEWNAME");
    assert!(*f1.field("ECMIN").unwrap() == 10);
    assert!(*f1.field("ECMAX").unwrap() == 20);
    assert!(*f1.field("ECDEF").unwrap() == 15);
    assert!(*f1.field("UNITS").unwrap() == "qm");

    assert_eq!(
        function.to_string(),
        "S2F30\n  <L [2]\n    <L [6]\n      <U1 1 >\n      <A \"NAME\">\n      <I8 0 >\n      <I8 10 >\n      <I8 5 >\n      <A \"mm\">\n    >\n    <L [6]\n      <U1 2 >\n      <A \"NEWNAME\">\n      <I8 10 >\n      <I8 20 >\n      <I8 15 >\n      <A \"qm\">\n    >\n  > ."
    );

    assert_eq!(
        def.to_string(),
        "[\n    {\n        ECID: U1/U2/U4/U8/I1/I2/I4/I8/A\n        ECNAME: A\n        ECMIN: BOOLEAN/I8/I1/I2/I4/F8/F4/U8/U1/U2/U4/A/B\n        ECMAX: BOOLEAN/I8/I1/I2/I4/F8/F4/U8/U1/U2/U4/A/B\n        ECDEF: BOOLEAN/I8/I1/I2/I4/F8/F4/U8/U1/U2/U4/A/B\n        UNITS: A\n    }\n    ...\n]"
    );
}

#[test]
fn custom_sfdl_function() {
    let def = Arc::new(
        dummy_def(
            1,
            1,
            "
                < L
                    < DSID >
                    < L DV
                        < L
                            <DVNAME>
                            <DVVAL>
                        >
                    >
                >
            ",
        )
        .unwrap(),
    );

    let function = StreamFunction::with(
        def.clone(),
        vdict! {
            "DSID" => "TESTDSID",
            "DV" => vlist![
                vdict! {"DVNAME" => "DVNAME1", "DVVAL" => "DVVAL1"},
                vdict! {"DVNAME" => "DVNAME2", "DVVAL" => "DVVAL2"},
            ],
        },
    )
    .unwrap();

    assert!(*function.field("DSID").unwrap() == "TESTDSID");
    let dv = function.field("DV").unwrap();
    assert!(*dv.at(0).unwrap().field("DVNAME").unwrap() == "DVNAME1");
    assert!(*dv.at(0).unwrap().field("DVVAL").unwrap() == "DVVAL1");
    assert!(*dv.at(1).unwrap().field("DVNAME").unwrap() == "DVNAME2");
    assert!(*dv.at(1).unwrap().field("DVVAL").unwrap() == "DVVAL2");

    assert_eq!(
        function.to_string(),
        "S1F1\n  <L [2]\n    <A \"TESTDSID\">\n    <L [2]\n      <L [2]\n        <A \"DVNAME1\">\n        <A \"DVVAL1\">\n      >\n      <L [2]\n        <A \"DVNAME2\">\n        <A \"DVVAL2\">\n      >\n    >\n  > ."
    );

    assert_eq!(
        def.to_string(),
        "{\n    DSID: U1/U2/U4/U8/I1/I2/I4/I8/A\n    DV: [\n        {\n            DVNAME: U1/U2/U4/U8/I1/I2/I4/I8/A\n            DVVAL: L/BOOLEAN/U1/U2/U4/U8/I1/I2/I4/I8/F4/F8/A/B\n        }\n        ...\n    ]\n}"
    );
}

#[test]
fn missing_opening_tag() {
    assert_parse_error("DSID", "\nDSID\n^-- Opening tag '<' expected");
}

#[test]
fn missing_opening_tag_extra_whitespace() {
    assert_parse_error(" DSID ", "\n DSID \n ^-- Opening tag '<' expected");
}

#[test]
fn missing_closing_tag() {
    assert_parse_error("< DSID", "\n< DSID\n      ^-- Closing tag '>' expected");
}

#[test]
fn invalid_closing_tag() {
    assert_parse_error(
        "< DSID INVALID_DATA",
        "\n< DSID INVALID_DATA\n       ^-- Closing tag '>' expected",
    );
}

#[test]
fn invalid_item() {
    assert_parse_error(
        "< INVALID >",
        "\n< INVALID >\n  ^-- Unknown data type INVALID",
    );
}

#[test]
fn invalid_closing_tag_in_list() {
    assert_parse_error(
        "< L < DSID >< DVVAL >",
        "\n< L < DSID >< DVVAL >\n                     ^-- Expected opening '<' or closing '>' tag",
    );
}
