"""GEM host using the Python secsgem library, testing the Rust oven equipment.

Interoperability test: the Rust equipment (examples/oven_equipment.rs) connects to this host,
which runs through the oven's GEM functions and checks the replies. Exit code 0 if all checks
passed.

    python oven_host.py --port 5000
"""

import argparse
import logging
import queue
import sys
import time

import secsgem.common
import secsgem.gem
import secsgem.hsms

TIMEOUT = 20

failures = []


def check(name, condition, detail=""):
    if condition:
        print(f"PASS {name}")
    else:
        print(f"FAIL {name} {detail}")
        failures.append(name)


def value(variable):
    """Plain value of a secsgem variable (or a plain value)."""
    return variable.get() if hasattr(variable, "get") else variable


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--address", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=5000)
    parser.add_argument("--recipe", default="BAKE_180")
    args = parser.parse_args()

    logging.basicConfig(level=logging.WARNING, format="%(asctime)s %(name)s: %(message)s")

    settings = secsgem.hsms.HsmsSettings(
        address=args.address,
        port=args.port,
        connect_mode=secsgem.hsms.HsmsConnectMode.PASSIVE,
        device_type=secsgem.common.DeviceType.HOST,
    )
    host = secsgem.gem.GemHostHandler(settings)

    events = queue.Queue()
    alarms = queue.Queue()

    def on_event(data):
        values = [value(v["value"]) for v in data["values"]]
        events.put((value(data["ceid"]), values))

    def on_alarm(_handler, alid, alcd, altx):
        alarms.put((value(alid), value(alcd), value(altx)))
        return 0

    host.events.collection_event_received += on_event
    host.callbacks.alarm_received = on_alarm

    host.enable()
    try:
        run(host, events, alarms, args.recipe)
    finally:
        host.disable()

    print(f"{len(failures)} failures")
    return 1 if failures else 0


def wait_events(events, count):
    received = []
    deadline = time.time() + TIMEOUT
    while len(received) < count and time.time() < deadline:
        try:
            received.append(events.get(timeout=0.5))
        except queue.Empty:
            pass
    return received


def run(host, events, alarms, recipe):
    check("communication established", host.waitfor_communicating(TIMEOUT))

    # S1F1 / S1F2
    s1f2 = host.settings.streams_functions.decode(host.are_you_there())
    check("S1F1 are you there", value(s1f2) == ["oven", "1.0.0"], value(s1f2))

    # S1F11 / S1F3 status variables
    svs = {sv["SVID"]: sv["SVNAME"] for sv in host.list_svs().get()}
    check("S1F11 status variable list", svs.get(100) == "OvenTemperature" and svs.get(101) == "OvenState", svs)
    values = host.request_svs([100, 101]).get()
    check("S1F3 status variables", abs(values[0] - 25.0) < 0.01 and values[1] == "IDLE", values)

    # S2F29 / S2F15 / S2F13 equipment constants
    ecs = {ec["ECID"]: ec for ec in host.list_ecs().get()}
    check("S2F29 equipment constant list", ecs.get(200, {}).get("ECNAME") == "MaxTemperature", ecs)
    check("S2F15 set equipment constant", host.set_ec(200, 300) == 0)
    check("S2F15 out of range denied", host.set_ec(200, 1000) != 0)
    check("S2F13 equipment constant", host.request_ec(200).get() == [300], host.request_ec(200).get())

    # S2F17 date and time
    s2f18 = host.settings.streams_functions.decode(host.send_and_waitfor_response(host.stream_function(2, 17)()))
    clock = value(s2f18)
    check("S2F17 date and time", len(clock) == 16 and clock.startswith(time.strftime("%Y%m%d")), clock)

    # S7 process programs
    ppids = host.get_process_program_list()
    check("S7F19 process program list", recipe in ppids, ppids)
    ppid, body = host.request_process_program(recipe)
    check("S7F5 process program request", value(ppid) == recipe and value(body) == "T=180;t=3600", (ppid, body))
    check("S7F3 process program send", host.send_process_program("FROM_HOST", "T=150;t=60") == 0)
    check("S7F19 contains sent program", "FROM_HOST" in host.get_process_program_list())

    # S2F33 / S2F35 / S2F37 report subscription
    host.subscribe_collection_event(300, [400, 100])
    host.subscribe_collection_event(301, [401])
    host.subscribe_collection_event(501, [101])

    # S2F41 remote command, acknowledged after execution
    reply = host.send_remote_command("BAKE", [["RECIPE", recipe], ["TEMP", "350"]])
    check(
        "S2F41 invalid parameter denied with CPACK",
        value(reply.HCACK) == 3 and value(reply.PARAMS) == [{"CPNAME": "TEMP", "CPACK": 2}],
        value(reply),
    )
    check("no event for denied command", events.empty())

    started = time.time()
    reply = host.send_remote_command("BAKE", [["RECIPE", recipe], ["TEMP", "180"]])
    check("S2F41 BAKE acknowledged with HCACK 0", value(reply.HCACK) == 0, value(reply))
    check("S2F42 sent after execution", time.time() - started >= 0.2)
    check("oven running after S2F42", host.request_svs([101]).get() == ["RUNNING"])

    # S6F11 event report
    received = wait_events(events, 1)
    check("S6F11 BakeStarted with report", received[:1] and received[0][0] == 300 and received[0][1][0] == recipe, received)

    # S5F1 alarm
    host.enable_alarm(500)
    reply = host.send_remote_command("ALARM", [])
    check("S2F41 ALARM", value(reply.HCACK) == 4, value(reply))
    try:
        alid, alcd, altx = alarms.get(timeout=TIMEOUT)
        check("S5F1 alarm report", alid == 500 and alcd & 0x80 and altx == "oven over temperature", (alid, alcd, altx))
    except queue.Empty:
        check("S5F1 alarm report", False, "no alarm received")
    received = wait_events(events, 1)
    check("S6F11 alarm event after alarm report", received[:1] and received[0][0] == 501, received)
    host.send_remote_command("CLEAR", [])
    try:
        alid, alcd, _ = alarms.get(timeout=TIMEOUT)
        check("S5F1 alarm cleared", alid == 500 and not alcd & 0x80, (alid, alcd))
    except queue.Empty:
        check("S5F1 alarm cleared", False, "no alarm received")

    # event order
    reply = host.send_remote_command("BURST", [["COUNT", "20"]])
    check("S2F41 BURST", value(reply.HCACK) == 0, value(reply))
    received = wait_events(events, 20)
    sequence = [values[0] for ceid, values in received if ceid == 301]
    check("S6F11 events in order", sequence == list(range(20)), sequence)

    # S1F15 / S1F17 offline / online
    check("S1F15 go offline", host.go_offline() == 0)
    check("S1F17 go online", host.go_online() == 0)


if __name__ == "__main__":
    sys.exit(main())
