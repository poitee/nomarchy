"""Exercise the installed rule generator in an unprivileged temporary root."""

import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
SYNC = REPO / "boot/sync-device-lockdown"
USB_IMPORT = """SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ENV{ID_USB_INTERFACES}=="?*", \\
  IMPORT{builtin}="hwdb 'usb-interface:v$env{ID_USB_VENDOR_ID}p$env{ID_USB_MODEL_ID}$env{ID_USB_INTERFACES}'"
"""
PRINTER = 'ENV{ID_PRINTER}=="1", GROUP="lp"'
USB_DEVICE = 'SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", '
# Minimum vendor input needed for the seven canonical nodes and static links.
NODES = """SUBSYSTEM=="drm", KERNEL=="renderD*", GROUP="render", MODE="0666"
SUBSYSTEM=="kfd", GROUP="render", MODE="0666"
SUBSYSTEM=="accel", GROUP="render", MODE="0666"
KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"
KERNEL=="vsock", MODE="0666"
KERNEL=="vhost-vsock", GROUP="kvm", MODE="0666", OPTIONS+="static_node=vhost-vsock"
KERNEL=="vhost-net", GROUP="kvm", MODE="0666", OPTIONS+="static_node=vhost-net"
"""


class DeviceLockdown(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.vendor = self.root / "usr/lib/udev/rules.d"
        self.vendor.mkdir(parents=True)
        self.rules = self.root / "etc/udev/rules.d"
        self.rules.mkdir(parents=True)
        for name in ("60-persistent-usb.rules", "90-omarchy-server-devices.rules"):
            shutil.copyfile(REPO / "default/udev" / name, self.rules / name)
        tmpfiles = self.root / "usr/lib/tmpfiles.d/static-nodes-permissions.conf"
        tmpfiles.parent.mkdir(parents=True)
        tmpfiles.write_text(
            "".join(f"z /dev/{dev} 0666 - kvm -\n" for dev in ("kvm", "vhost-net", "vhost-vsock"))
        )
        self.defaults = self.vendor / "50-udev-default.rules"
        self.shadow = self.rules / self.defaults.name
        self.defaults.write_text(
            'ACTION=="remove", GOTO="default_end"\n'
            + USB_IMPORT
            + PRINTER
            + "\n"
            + NODES
            + 'LABEL="default_end"\n'
        )

    def sync(self, *args, status=0):
        result = subprocess.run(
            [sys.executable, str(SYNC), "--root", str(self.root), *args],
            check=False,
            text=True,
            capture_output=True,
        )
        self.assertEqual(result.returncode, status, result.stderr)
        return result.stderr

    def check_nodes(self):
        self.sync("--require-vendor")
        self.sync("--validate-only", "--require-tmpfiles")
        rules = self.shadow.read_text().splitlines()
        for node in NODES.splitlines():
            expected = node.replace('"0666"', '"0660"')
            if node.startswith('KERNEL=="vsock"'):
                expected = 'KERNEL=="vsock", GROUP="kvm", MODE="0660"'
            self.assertEqual(rules.count(expected), 1, expected)
        tmp = (self.root / "etc/tmpfiles.d/static-nodes-permissions.conf").read_text()
        entries = [line.split() for line in tmp.splitlines()]
        for node in ("kvm", "vsock", "vhost-net", "vhost-vsock"):
            self.assertIn(["z", f"/dev/{node}", "0660", "-", "kvm", "-"], entries)

    def test_usb_hardware_database(self):
        (self.vendor / "70-uaccess.rules").write_text(
            'ENV{ID_PTP_MTP}=="1", TAG+="uaccess"\nENV{ID_SMARTCARD_READER}=="1", TAG+="uaccess"\n'
        )
        (self.vendor / "99-systemd.rules").write_text(
            "".join(
                f'ENV{{{key}}}=="1", TAG+="systemd", ENV{{SYSTEMD_WANTS}}+="{target}.target", ENV{{SYSTEMD_USER_WANTS}}+="{target}.target"\n'
                for key, target in (("ID_PRINTER", "printer"), ("ID_SMARTCARD_READER", "smartcard"))
            )
        )
        self.check_nodes()
        self.assertIn(USB_DEVICE + PRINTER, self.shadow.read_text().splitlines())

    def test_legacy_printers(self):
        legacy = USB_DEVICE + 'ENV{ID_USB_INTERFACES}=="*:0701??:*", GROUP="lp"'
        self.defaults.write_text(self.defaults.read_text().replace(USB_IMPORT + PRINTER, legacy))
        self.check_nodes()
        self.assertIn(legacy, self.shadow.read_text().splitlines())

    def test_camera_links_stay_under_u3v(self):
        name = "60-persistent-usb.rules"
        vendor = self.vendor / name
        vendor.write_text(
            'ENV{ID_SERIAL}=="?*", SYMLINK+="$env{ID_LINK_DIR}/by-id/$env{ID_BUS}-$env{ID_SERIAL}"\n'
        )
        override = self.rules / name
        subprocess.run(["udevadm", "verify", "--no-style", str(override)], check=True)
        self.check_nodes()
        rules = override.read_text()
        self.assertIn('ENV{ID_LINK_DIR}!="u3v", GOTO="nomarchy_usb_end"', rules)
        links = [s.split("SYMLINK+=", 1)[1] for s in rules.splitlines() if "SYMLINK+=" in s]
        self.assertEqual(
            links,
            [
                '"u3v/by-id/$env{ID_BUS}-$env{ID_SERIAL}"',
                '"u3v/by-path/$env{ID_PATH_WITH_USB_REVISION}"',
                '"u3v/by-path/$env{ID_PATH}"',
            ],
        )
        override.unlink()
        self.assertIn("protected SYMLINK substitution", self.sync("--validate-only", status=78))

    def test_unknown_printer_group_does_not_get_usb_scope(self):
        self.defaults.write_text(
            self.defaults.read_text().replace(PRINTER, 'ENV{ID_PRINTER}=="1", GROUP="other"')
        )
        self.assertIn("not provably disjoint", self.sync("--require-vendor", status=78))
        self.assertFalse(self.shadow.exists())

    def test_unrecognized_import_stops_before_writing(self):
        self.defaults.write_text(self.defaults.read_text().replace("usb-interface:", "unrecognized:"))
        self.assertIn("unallowlisted IMPORT", self.sync("--require-vendor", status=78))
        self.assertFalse(self.shadow.exists())

    def test_local_hardware_database_cannot_set_access_flags(self):
        override = self.root / "etc/udev/hwdb.d/local.hwdb"
        override.parent.mkdir(parents=True)
        for key in ("ID_PTP_MTP", "ID_PRINTER", "ID_SMARTCARD_READER"):
            with self.subTest(key=key):
                override.write_text(f"usb-interface:*\n {key}=1\n")
                self.assertIn("uaccess-chain hwdb property", self.sync("--require-vendor", status=78))


if __name__ == "__main__":
    unittest.main()
