import unittest
from unittest.mock import patch

import wifi_bridge as wifi


class WifiBridgeTests(unittest.TestCase):
    def test_windows(self):
        networks = """SSID 1 : Café: sala
    BSSID 1 : 00:11:22:33:44:55
    Sinal : 62%
    BSSID 2 : 00:11:22:33:44:56
    Sinal : 81%
SSID 2 :
    Signal : 99%
SSID 3 : Visitante
    Signal : 41%"""
        self.assertEqual(wifi.windows(networks, " SSID : Visitante\r\n"),
                         [("Café: sala", 81, False), ("Visitante", 41, True)])

    @patch("wifi_bridge.shutil.which", side_effect=lambda name: name == "nmcli")
    @patch("wifi_bridge.output", return_value=":88:B\n*:50:A:1\n:72:A:1\n:99:")
    def test_linux(self, output, which):
        self.assertEqual(wifi.snapshot(), b"YWN1\n1 72 A:1\n0 88 B\n.\n")

    @patch("wifi_bridge.scan", side_effect=OSError)
    def test_unavailable(self, scan):
        self.assertEqual(wifi.snapshot(), b"YWN1!\n")

    @patch("wifi_bridge.shutil.which", return_value="powershell.exe")
    @patch("wifi_bridge.output", side_effect=["98 1 1", "71 1 9", "12 0 2", "100 1 128", "101 1 1", OSError()])
    def test_battery(self, output, which):
        for expected in (b"YBP 98 1\n", b"YBP 71 2\n", b"YBP 12 0\n", b"YBP-\n", b"YBP!\n", b"YBP!\n"):
            self.assertEqual(wifi.battery_snapshot(), expected)

    def test_empty(self):
        self.assertEqual(wifi.windows("Existem 0 redes visíveis.", ""), [])


class BluetoothBridgeTests(unittest.TestCase):
    identifier = "AABBCCDDEEFF"
    example = {"AABBCCDDEEFF": {"name": "Fone\n Bluetooth", "paired": True, "connected": True}}

    @patch("wifi_bridge.bluetooth_devices")
    def test_snapshot_keeps_id_and_sanitizes_name(self, devices):
        devices.return_value = ("windows", self.example)
        bridge = wifi.Bluetooth(None)
        self.assertIn(b"D AABBCCDDEEFF 11 Fone Bluetooth\n", bridge.snapshot())
        self.assertEqual(bridge.inventory(), b"YBT W\n1 Fone Bluetooth\n.\n")

    @patch("wifi_bridge.Bluetooth.action")
    @patch("wifi_bridge.bluetooth_devices")
    def test_unknown_targets_cannot_request_host_actions(self, devices, action):
        devices.return_value = ("windows", self.example)
        bridge = wifi.Bluetooth(None)
        bridge.snapshot()
        self.assertIn(b"R UNKNOWN\n", bridge.execute("pair", "112233445566"))
        action.assert_not_called()

    @patch("wifi_bridge.windows_bluetooth")
    @patch("wifi_bridge.bluetooth_devices")
    def test_output_is_reported_only_after_opening_endpoint(self, devices, windows):
        from unittest.mock import Mock
        devices.return_value = ("windows", self.example)
        windows.return_value = {"endpoints": ["render"]}
        audio = Mock(selected="", failed=False)
        bridge = wifi.Bluetooth(audio)
        bridge.snapshot()
        audio.select.return_value = False
        self.assertIn(b"R NOOUTPUT\n", bridge.execute("output", self.identifier))
        def select(identity, endpoint):
            audio.selected = identity
            return endpoint == "render"
        audio.select.side_effect = select
        response = bridge.execute("output", self.identifier)
        self.assertIn(b"R OUTPUT\n", response)
        self.assertIn(b"A AABBCCDDEEFF\n", response)


if __name__ == "__main__":
    unittest.main()
