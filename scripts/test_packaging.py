import struct
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

import export_runtime
import prepare_gpac
from verify_runtime import clean_environment, pe_imports, verify_binary, verify_modules
from package import APP_ID, BINARY, ROOT, build_msi, guid, verify_app


def pe_fixture(direct="kernel32.dll", delayed=None):
    image = bytearray(1024)
    image[:2] = b"MZ"
    struct.pack_into("<I", image, 0x3C, 0x80)
    image[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<HH", image, 0x84, 0x8664, 1)
    struct.pack_into("<H", image, 0x94, 240)
    optional = 0x98
    struct.pack_into("<H", image, optional, 0x20B)
    struct.pack_into("<H", image, optional + 68, 2)
    struct.pack_into("<I", image, optional + 120, 0x1000)
    section = optional + 240
    struct.pack_into("<IIII", image, section + 8, 512, 0x1000, 512, 512)
    struct.pack_into("<I", image, 0x20C, 0x1080)
    image[0x280:0x280 + len(direct) + 1] = direct.encode() + b"\0"
    if delayed:
        struct.pack_into("<I", image, optional + 112 + 13 * 8, 0x10A0)
        struct.pack_into("<II", image, 0x2A0, 1, 0x10E0)
        image[0x2E0:0x2E0 + len(delayed) + 1] = delayed.encode() + b"\0"
    return image


class InstallerIdentityTests(unittest.TestCase):
    def test_gpac_source_bundle_is_identical_on_both_desktop_platforms(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            source = root / prepare_gpac.ARCHIVE.name
            source.write_bytes(b"stand-in for the verified upstream archive")
            archives = []
            for platform in ("darwin", "win32"):
                with patch.object(prepare_gpac, "source_archive", return_value=source), \
                        patch("sys.platform", platform):
                    archive = prepare_gpac.source_bundle(root)
                archives.append((archive.name, archive.read_bytes()))
            self.assertEqual(archives[0], archives[1])
            with ZipFile(archive) as bundle:
                self.assertEqual(bundle.read(source.name), source.read_bytes())
                for name in ("CMakeLists.txt", "remux.c", "README.md"):
                    self.assertEqual(bundle.read(name), (prepare_gpac.RECIPE / name).read_bytes())

    def test_renamed_msi_still_replaces_the_ac4_player_install(self):
        # Every MSI released as MacinDecode AC-4 Player carried this UpgradeCode;
        # a different one would install beside it rather than over it.
        self.assertEqual(guid("upgrade"), "{1480C849-8AF0-55F3-83A0-3F71183BDEE7}")
        self.assertNotIn("ac4", APP_ID)
        self.assertNotEqual(guid("executable"), guid("upgrade"))


class RuntimeAuditTests(unittest.TestCase):
    def test_msi_includes_every_staged_export_library(self):
        wix = ET.parse(ROOT / "packaging/windows/player.wxs")
        files = wix.findall(".//w:Directory[@Id='EXPORTFOLDER']/w:Component/w:File",
                            {"w": "http://wixtoolset.org/schemas/v4/wxs"})
        self.assertCountEqual(
            [file.attrib["Source"] for file in files],
            [f"$(var.ExportRuntime)\\{name}" for name in export_runtime.NAMES["windows"]],
        )

    def test_system_dxil_converter_is_distinct_from_the_dxc_runtime(self):
        with tempfile.TemporaryDirectory() as folder:
            binary = Path(folder) / "player.exe"
            system = Path(folder) / "System32"
            modules = {str(binary), str(system / "kernel32.dll"), str(system / "dxilconv.dll")}
            verify_modules(modules, binary, {"SYSTEMROOT":str(system)}, True)
            for name in ("dxil.dll", "dxcompiler.dll"):
                with self.subTest(name=name), self.assertRaisesRegex(RuntimeError, "non-system dependency"):
                    verify_modules(modules | {str(system / name)}, binary, {"SYSTEMROOT":str(system)}, True)

    def test_msi_authoring_rejects_extra_payload_before_invoking_wix(self):
        with tempfile.TemporaryDirectory() as folder:
            binary = Path(folder) / (BINARY + ".exe")
            binary.write_bytes(b"executable")
            (binary.parent / "libopenblas.dll").write_bytes(b"unwanted runtime")
            with self.assertRaisesRegex(RuntimeError, "only the executable"):
                build_msi(binary, "0.1.0", binary.parent / "player.msi")

    def test_app_payload_rejects_native_libraries(self):
        with tempfile.TemporaryDirectory() as folder:
            app = Path(folder) / "Player.app"
            for name in ["Contents/Info.plist", "Contents/MacOS/" + BINARY,
                         "Contents/Resources/app.icns", "Contents/_CodeSignature/CodeResources",
                         "Contents/Frameworks/libmradm_capi.dylib"]:
                path = app / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"fixture")
            with self.assertRaisesRegex(RuntimeError, "Unexpected app payload"):
                verify_app(app, "0.1.0")

    def test_mapping_layer_is_scoped_to_the_windows_graphics_package(self):
        from verify_runtime import windows_graphics_driver
        env = {"PROGRAMFILES": r"C:\Program Files"}
        package = r"C:\Program Files\WindowsApps\Microsoft.D3DMappingLayers_1.2608.3.0_x64__8wekyb3d8bbwe\x64\vulkan_dzn.dll"
        self.assertTrue(windows_graphics_driver(package, env))
        self.assertTrue(windows_graphics_driver(package.replace("vulkan_dzn.dll", "DXIL.dll"), env))
        self.assertFalse(windows_graphics_driver(package.replace("8wekyb3d8bbwe", "other"), env))
        self.assertFalse(windows_graphics_driver(package.replace("vulkan_dzn.dll", "avcodec-63.dll"), env))

    def test_windows_environment_preserves_system_root_and_removes_developer_paths(self):
        for spelling in ["SystemRoot", "SYSTEMROOT", "systemroot"]:
            env = clean_environment({spelling:r"C:\Windows", "Path":r"D:\developer-tools", "WGPU_BACKEND":"vulkan", "DYLD_LIBRARY_PATH":"/custom"}, True)
            self.assertEqual(env["SYSTEMROOT"], r"C:\Windows")
            self.assertEqual(env["PATH"], r"C:\Windows\System32;C:\Windows")
            self.assertNotIn("WGPU_BACKEND", env)
            self.assertEqual(env["VK_LOADER_LAYERS_DISABLE"], "~implicit~")
            self.assertNotIn("DYLD_LIBRARY_PATH", env)

    def check_image(self, image, operation):
        with tempfile.TemporaryDirectory() as folder:
            binary = Path(folder) / "player.exe"
            binary.write_bytes(image)
            return operation(binary)

    def test_accepts_system_imports(self):
        result = self.check_image(pe_fixture(), lambda binary: verify_binary(binary, "x86_64-pc-windows-msvc"))
        self.assertEqual(result["direct"], ["kernel32.dll"])
        # SMTC wraps the in-memory cover stream with this system API set.
        stream = "api-ms-win-shcore-stream-winrt-l1-1-0.dll"
        result = self.check_image(pe_fixture(direct=stream), lambda binary: verify_binary(binary, "x86_64-pc-windows-msvc"))
        self.assertEqual(result["direct"], [stream])

    def test_rejects_dynamic_crt_and_sqlite(self):
        for library in ["VCRUNTIME140.dll", "MSVCP140.dll", "sqlite3.dll", "api-ms-win-crt-runtime-l1-1-0.dll", "mradm_capi.dll", "libopenblas.dll", "libgfortran-5.dll", "dxcompiler.dll"]:
            with self.subTest(library=library), self.assertRaisesRegex(RuntimeError, "Unexpected DLL"):
                self.check_image(pe_fixture(direct=library), lambda binary: verify_binary(binary, "x86_64-pc-windows-msvc"))

    def test_delay_imports_are_audited(self):
        image = pe_fixture(delayed="custom-renderer.dll")
        self.assertEqual(self.check_image(image, pe_imports)["delay"], ["custom-renderer.dll"])
        with self.assertRaisesRegex(RuntimeError, "custom-renderer"):
            self.check_image(image, lambda binary: verify_binary(binary, "x86_64-pc-windows-msvc"))

    def test_runtime_does_not_allow_adjacent_or_framework_libraries(self):
        with tempfile.TemporaryDirectory() as folder:
            binary = Path(folder) / "player.exe"
            system = Path(folder) / "System32"
            modules = {str(binary), str(system / "kernel32.dll"), str(Path(folder) / "libopenblas.dll")}
            with self.assertRaisesRegex(RuntimeError, "non-system dependency"):
                verify_modules(modules, binary, {"SYSTEMROOT":str(system)}, True)
            modules = {str(binary), "/usr/lib/libSystem.B.dylib", str(Path(folder) / "Contents/Frameworks/libmradm_capi.dylib")}
            with self.assertRaisesRegex(RuntimeError, "non-system library"):
                verify_modules(modules, binary, {}, False)

    def test_rejects_wrong_architecture_and_console_executable(self):
        for offset, value in [(0x84, 0xAA64), (0x98 + 68, 3)]:
            image = pe_fixture()
            struct.pack_into("<H", image, offset, value)
            with self.assertRaises(RuntimeError):
                self.check_image(image, pe_imports)


if __name__ == "__main__":
    unittest.main()
