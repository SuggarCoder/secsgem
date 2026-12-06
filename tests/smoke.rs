mod common;

use common::*;
use secsgem::common::Settings;
use secsgem::gem::GemHostHandler;

#[test]
fn host_establishes_communication() {
    let settings = MockSettings::new();
    let protocol = settings.protocol();
    let host = GemHostHandler::new(settings.clone());
    host.enable();
    protocol.simulate_connect();
    let s1f13 = protocol.expect_function(13).expect("S1F13");
    let s1f14 = host
        .stream_function_with(
            1,
            14,
            secsgem::vdict! {"COMMACK" => 0, "MDLN" => secsgem::vlist![]},
        )
        .unwrap();
    protocol.simulate_function(&s1f14, s1f13.header.system());
    assert!(host.waitfor_communicating(Some(std::time::Duration::from_secs(1))));
    let _ = settings.name();
    host.disable();
}
