"""GEM equipment using the Python secsgem library, tested by the Rust oven host.

Interoperability test: this equipment connects to the Rust host (examples/oven_host.rs), which
runs through the GEM functions and checks the replies. Same ids as examples/oven_equipment.rs.

    python oven_equipment.py --port 5000
"""

import argparse
import logging
import threading
import time

import secsgem.common
import secsgem.gem
import secsgem.hsms
import secsgem.secs


class Oven(secsgem.gem.GemEquipmentHandler):
    def __init__(self, settings):
        super().__init__(settings)
        self._mdln = "pyoven"
        self._softrev = "0.2.0"

        self.temperature = 25.0
        self.state = "IDLE"

        variables = secsgem.secs.variables
        self.status_variables.update({
            100: secsgem.gem.StatusVariable(100, "OvenTemperature", "degC", variables.F4),
            101: secsgem.gem.StatusVariable(101, "OvenState", "", variables.String),
        })
        self.data_values.update({
            400: secsgem.gem.DataValue(400, "BakeRecipe", variables.String, False),
            401: secsgem.gem.DataValue(401, "Sequence", variables.U4, False),
        })
        self.data_values[400].value = ""
        self.data_values[401].value = 0
        self.equipment_constants.update({
            200: secsgem.gem.EquipmentConstant(200, "MaxTemperature", 0, 400, 250, "degC", variables.U4, False),
        })
        self.equipment_constants[200].value = 250
        self.collection_events.update({
            300: secsgem.gem.CollectionEvent(300, "BakeStarted", [400]),
            301: secsgem.gem.CollectionEvent(301, "SequenceEvent", [401]),
            302: secsgem.gem.CollectionEvent(302, "BakeStopped", []),
            501: secsgem.gem.CollectionEvent(501, "OverTemperatureSet", []),
            502: secsgem.gem.CollectionEvent(502, "OverTemperatureCleared", []),
        })
        self.alarms.update({
            500: secsgem.gem.Alarm(500, "OverTemperature", "oven over temperature", 2, 501, 502),
        })
        self.remote_commands.update({
            "BAKE": secsgem.gem.RemoteCommand("BAKE", "start baking", ["RECIPE", "TEMP"], 300),
            "ALARM": secsgem.gem.RemoteCommand("ALARM", "set alarm", [], 302),
            "BURST": secsgem.gem.RemoteCommand("BURST", "trigger events", ["COUNT"], 302),
        })

        self.callbacks.rcmd_BAKE = self.rcmd_bake
        self.callbacks.rcmd_ALARM = self.rcmd_alarm
        self.callbacks.rcmd_BURST = self.rcmd_burst

    def on_sv_value_request(self, svid, sv):
        if sv.svid == 100:
            return sv.value_type(self.temperature)
        if sv.svid == 101:
            return sv.value_type(self.state)
        return []

    def rcmd_bake(self, RECIPE, TEMP):  # noqa: N803
        self.state = "RUNNING"
        self.data_values[400].value = RECIPE

    def rcmd_alarm(self):
        # the Python library handles messages on its dispatcher thread, sending from the
        # callback would block until T3
        threading.Thread(target=self.set_alarm, args=(500,), daemon=True).start()

    def rcmd_burst(self, COUNT):  # noqa: N803
        def burst():
            for sequence in range(int(COUNT)):
                self.data_values[401].value = sequence
                self.trigger_collection_events([301])

        threading.Thread(target=burst, daemon=True).start()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--address", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=5000)
    parser.add_argument("--seconds", type=int, default=60)
    args = parser.parse_args()

    logging.basicConfig(level=logging.WARNING, format="%(asctime)s %(name)s: %(message)s")

    settings = secsgem.hsms.HsmsSettings(
        address=args.address,
        port=args.port,
        connect_mode=secsgem.hsms.HsmsConnectMode.ACTIVE,
        device_type=secsgem.common.DeviceType.EQUIPMENT,
    )
    oven = Oven(settings)
    oven.enable()
    print(f"python oven equipment connecting to {args.address}:{args.port}", flush=True)
    time.sleep(args.seconds)
    oven.disable()


if __name__ == "__main__":
    main()
