"""Which disks deploy/disk/disk-helper offers, and which requests it takes. The facts of sysfs and udev are invented."""
import io
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.dont_write_bytecode = True  # deploy/disk/ holds only what deploy.sh installs
loader = SourceFileLoader("disk_helper", str(ROOT / "deploy" / "disk" / "disk-helper"))
helper = module_from_spec(spec_from_loader(loader.name, loader))
loader.exec_module(helper)

ID = "01234567-89ab-cdef-0123-456789abcdef"
OTHER_ID = "11234567-89ab-cdef-0123-456789abcdef"
USB = "platform/usb1/1-1"


class DiskHelperTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.links = self.root / "class"
        self.udev = self.root / "udev"
        self.state = self.root / "state"
        for path in (self.links, self.udev, self.state):
            path.mkdir()
        self.count = 0
        self.add("mmcblk0", "platform/mmc")
        self.system = {self.add("mmcblk0p2", "platform/mmc", "mmcblk0", self.ext4(OTHER_ID[:-1] + "0"))}

    def ext4(self, disk_id=ID, label="Backup"):
        return {"ID_FS_USAGE": "filesystem", "ID_FS_TYPE": "ext4", "ID_FS_UUID": disk_id, "ID_FS_LABEL": label}

    def add(self, name, bus, disk=None, properties=None, slaves=()):
        """`disk`: the device is a partition of it. Returns the device number."""
        self.count += 1
        path = self.root / "devices" / bus / (disk or "") / name
        (path / "holders").mkdir(parents=True)
        (path / "slaves").mkdir()
        (path / "dev").write_text(f"8:{self.count}\n")
        (path / "size").write_text("2000\n")
        if disk:
            (path / "partition").write_text("1\n")
        for slave in slaves:
            target = (self.links / slave).resolve()
            (path / "slaves" / slave).symlink_to(target)
            (target / "holders" / name).symlink_to(path)
        (self.links / name).symlink_to(path)
        lines = [f"E:{key}={value}\n" for key, value in (properties or {}).items()]
        (self.udev / f"b8:{self.count}").write_text("S:some/link\n" + "".join(lines))
        return f"8:{self.count}"

    def disks(self):
        return helper.list_disks(self.links, self.udev, self.system)

    def test_lists_a_usb_partition_whether_mounted_or_not(self):
        self.add("sda", USB, properties={"ID_MODEL": "Model"})
        self.add("sda1", USB, "sda", self.ext4())
        self.assertEqual(self.disks(), [(ID, "Backup", "1024000", "ext4", "ok")])

    def test_takes_the_model_without_a_label_and_a_disk_without_partitions(self):
        self.add("sda", USB, properties={**self.ext4(label=""), "ID_MODEL": "Model"})
        self.assertEqual(self.disks(), [(ID, "Model", "1024000", "ext4", "ok")])

    def test_another_file_system_has_a_reason(self):
        self.add("sda", USB)
        self.add("sda1", USB, "sda", {"ID_FS_USAGE": "filesystem", "ID_FS_TYPE": "exfat", "ID_FS_UUID": "1234-ABCD"})
        self.assertEqual(self.disks(), [("1234-ABCD", "sda1", "1024000", "exfat", "not_ext4")])

    def test_leaves_out_raid_lvm_encrypted_swap_unformatted_and_internal_disks(self):
        for number, properties in enumerate((
            {"ID_FS_USAGE": "raid", "ID_FS_TYPE": "linux_raid_member", "ID_FS_UUID": ID},
            {"ID_FS_USAGE": "raid", "ID_FS_TYPE": "LVM2_member", "ID_FS_UUID": ID},
            {"ID_FS_USAGE": "crypto", "ID_FS_TYPE": "crypto_LUKS", "ID_FS_UUID": ID},
            {"ID_FS_USAGE": "other", "ID_FS_TYPE": "swap", "ID_FS_UUID": ID},
            None,
        )):
            self.add(f"sd{number}", USB)
            self.add(f"sd{number}p1", USB, f"sd{number}", properties)
        self.add("nvme0n1", "platform/pci", properties=self.ext4())
        self.assertEqual(self.disks(), [])

    def test_leaves_out_a_member_that_looks_like_a_file_system(self):
        # The RAID metadata at the end of the disk leaves the file system of the array visible on each member.
        self.add("sda", USB)
        self.add("sda1", USB, "sda", self.ext4())
        self.add("sdb", USB)
        self.add("sdb1", USB, "sdb", self.ext4(OTHER_ID))
        self.add("md0", "virtual", properties=self.ext4(), slaves=("sda1", "sdb"))
        self.assertEqual(self.disks(), [])

    def test_leaves_out_every_partition_of_a_usb_system_disk(self):
        self.add("sda", USB)
        self.system = {self.add("sda2", USB, "sda", self.ext4())}
        self.add("sda3", USB, "sda", self.ext4(OTHER_ID))
        self.assertEqual(self.disks(), [])

    def test_leaves_out_the_disk_below_an_encrypted_system(self):
        self.add("sda", USB)
        self.add("sda2", USB, "sda", {"ID_FS_USAGE": "crypto"})
        self.add("sda3", USB, "sda", self.ext4(OTHER_ID))
        self.system = {self.add("dm-0", "virtual", properties=self.ext4(), slaves=("sda2",))}
        self.assertEqual(self.disks(), [])

    def test_lists_nothing_if_the_system_disk_is_unknown(self):
        self.system = {"0:42"}
        with self.assertRaises(helper.Refused):
            self.disks()

    def test_the_same_id_twice_cannot_be_chosen(self):
        for name in ("sda", "sdb"):
            self.add(name, USB, properties=self.ext4())
        self.assertEqual([disk[-1] for disk in self.disks()], ["id_not_unique"] * 2)

    def test_an_id_that_is_a_path_cannot_be_chosen(self):
        self.add("sda", USB, properties=self.ext4("../../vda"))
        self.assertEqual(self.disks()[0][-1], "id_not_unique")

    def test_the_name_cannot_control_a_terminal_or_the_list(self):
        self.add("sda", USB, properties=self.ext4(label="a\tb\x1b[2J\u202ec" + "d" * 100))
        name = self.disks()[0][1]
        self.assertTrue(name.startswith("a_b_[2J_cd"))
        self.assertEqual(len(name), helper.MAXIMUM_NAME_LENGTH)

    def test_chooses_only_an_id_that_can_be_chosen(self):
        self.add("sda", USB, properties=self.ext4())
        self.add("sdb", USB, properties={"ID_FS_USAGE": "filesystem", "ID_FS_TYPE": "exfat", "ID_FS_UUID": OTHER_ID})
        disks = self.disks()
        for refused in (OTHER_ID, "", "-", "/dev/vda", f"../{ID}", f"{ID}\n{ID}", ID.upper(), f"/dev/disk/by-uuid/{ID}"):
            with self.subTest(refused), self.assertRaises(helper.Refused) as raised:
                helper.choose(refused, disks, self.state)
            if refused:
                self.assertNotIn(refused, str(raised.exception).split())
        self.assertEqual(list(self.state.iterdir()), [])
        for _ in range(2):
            helper.choose(ID, disks, self.state)
            self.assertEqual(os.readlink(self.state / "device"), f"/dev/disk/by-uuid/{ID}")
            self.assertEqual((self.state / "chosen").read_text(), ID + "\n")

    def test_root_accepts_only_a_disk_of_its_own_list(self):
        self.add("sda", USB, properties=self.ext4())
        self.add("sdb", USB, properties={"ID_FS_USAGE": "raid", "ID_FS_TYPE": "linux_raid_member", "ID_FS_UUID": OTHER_ID})
        disks = self.disks()
        mount = self.root / "mount"
        mount.mkdir()
        proposal = self.state / "device"

        def is_refused():
            (mount / "device").symlink_to("/dev/disk/by-uuid/former")
            with self.assertRaises(helper.Refused):
                helper.check(disks, self.state, mount)
            return list(mount.iterdir()) == []

        self.assertTrue(is_refused())
        for target in (str(self.root / "image"), "/dev/sda", ID, f"/dev/disk/by-uuid/../{ID}", f"/dev/disk/by-uuid/{OTHER_ID}",
                       f"/tmp/dev/disk/by-uuid/{ID}", "/dev/disk/by-uuid/"):
            with self.subTest(target):
                proposal.symlink_to(target)
                self.assertTrue(is_refused())
                proposal.unlink()
        proposal.write_text(ID)
        self.assertTrue(is_refused())
        proposal.unlink()
        proposal.symlink_to(f"/dev/disk/by-uuid/{ID}")
        helper.check(disks, self.state, mount)
        self.assertEqual([path.name for path in mount.iterdir()], ["candidate"])
        self.assertEqual(os.readlink(mount / "candidate"), f"/dev/disk/by-uuid/{ID}")

    def test_a_request_of_deploy_comes_first_and_one_of_the_container_cannot_stop_the_list(self):
        self.add("sda", USB, properties=self.ext4())
        self.add("sdb", USB, properties=self.ext4(OTHER_ID))
        root_request, backup_request = self.root / "root-choice", self.root / "backup-choice"
        disks = self.disks()
        with mock.patch.multiple(helper, REQUEST=root_request, BACKUP_REQUEST=backup_request, STATE_DIRECTORY=self.state,
                                 list_disks=lambda *_: disks), redirect_stdout(io.StringIO()):
            backup_request.symlink_to("/etc/hostname")
            helper.main([])
            self.assertEqual(len((self.state / "disks").read_text().splitlines()), 2)
            self.assertFalse((self.state / "device").is_symlink())

            backup_request.unlink()
            backup_request.write_text(ID)
            helper.main([])
            self.assertEqual(os.readlink(self.state / "device"), f"/dev/disk/by-uuid/{ID}")

            root_request.write_text(OTHER_ID)
            helper.main([])
            self.assertEqual(os.readlink(self.state / "device"), f"/dev/disk/by-uuid/{OTHER_ID}")
            root_request.write_text("/dev/sda")
            with self.assertRaises(helper.Refused):
                helper.main([])

    def test_reads_only_a_small_file_as_request(self):
        request = self.root / "choice"
        self.assertIsNone(helper.read_request(request))
        request.write_text(ID + "\n")
        self.assertEqual(helper.read_request(request), ID)
        request.write_text(ID + "x" * 1_000_000)
        self.assertNotEqual(helper.read_request(request), ID)
        for make in (
            lambda: request.symlink_to("/etc/hostname"),
            lambda: os.mkfifo(request),
            lambda: request.mkdir(),
        ):
            request.unlink()
            make()
            with self.assertRaises(helper.Refused):
                helper.read_request(request)


if __name__ == "__main__":
    unittest.main()
