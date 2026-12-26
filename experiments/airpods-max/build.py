"""Build the console probe on Windows using the inbox x64 C# compiler."""
import argparse
import hashlib
import io
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import urllib.request

HERE = Path(__file__).resolve().parent
SOURCE = "https://codeload.github.com/jallkay/PodPC/tar.gz/refs/tags/v0.11.1"
DIGEST = "8da889a9b4974b80e4c70e9b0cc017f2e27f201fea5469be8399d9cb0fcde331"


def hook(text, before, after, count=1):
    if text.count(before) != count:
        raise ValueError("Wrong PodPC source for " + before)
    return text.replace(before, after)


def adapt(name, text):
    # Only the console transport is used. Do not start PodPC's IPC server or
    # expose sensor data to other pipe clients. Leave its privacy checks intact.
    if name == "HciService.cs":
        text = hook(text, "pipe.Start();", "// No pipe clients in this build.", 2)
        text = hook(text, "HciLog.EnableFile();", "// No persistent HCI log.", 4)
        text = hook(text, "0x200A, 0x201F", "0x200A, 0x201F, 0x202D")
        text = hook(text, "new L2capMitm(airpods.Address, pipe)",
                    "new L2capMitm(airpods.Address, MaxProbe.Sensor)")
        text = hook(text, "pipe.AttachProxy(mitm, mitmLock, waker);",
                    "mitm.ThrottleOtherPages = false; MaxProbe.Attach(mitm, mitmLock, waker);")
        # PodPC's SYSTEM service backs up pairing keys. This console app
        # stays at administrator level and never reads or writes those keys.
        text = hook(text, 'Pairings.AllowClassicHid = args.Any(a => a.Equals('
                    '"--allow-classic-hid", StringComparison.OrdinalIgnoreCase));', '')
        text = hook(text, 'Run("Pairings", Pairings.SelfTest),', '')
        text = hook(text, 'try { Pairings.CarryLeDeviceIds(); } catch (Exception e) '
                    '{ HciLog.Info("[pairings] carry IDs: " + e.Message); }', '')
        text = hook(text, 'var d = new AirPodsInfo();\n                        d.Name',
                    '''if ((info.ulClassofDevice >> 8 & 31) == 5) MaxProbe.HasPeripheral = true;
                        var d = new AirPodsInfo();
                        d.Name''')
    elif name == "DriverSwap.cs":
        text = hook(text, 'Path.Combine(pd, "PodPC")', 'Path.Combine(pd, "MaxProbe")')
        # The service/INF can already point at BTHUSB while WinUSB is still
        # loaded. Let PodPC's port-cycle recovery handle this case.
        text = hook(text, "if (a == null || !a.Started || a.HasProblem) return false;",
                    "if (a == null || !a.Started || a.HasProblem || a.NeedRestart) return false;")
        text = hook(text, "WaitForService(id, want, 12000)", "WaitForService(id, want, reboot ? 0 : 12000)")
        text = hook(text, "var deps = sc.DependentServices",
                    """if (sc.Status == System.ServiceProcess.ServiceControllerStatus.Running) return;
                var deps = sc.DependentServices""")
        # Elevated OpenSSH sessions can default to the individual user as
        # owner. Create the backup as Administrators, as the restore guard requires.
        text = hook(text, "Directory.CreateDirectory(dir, ds);", """
            ds.SetOwner(new SecurityIdentifier(WellKnownSidType.BuiltinAdministratorsSid, null));
            Directory.CreateDirectory(dir, ds);""")
        text = hook(text, "if (!DsNative.MoveFileExW(tmp,", """
        var security = new FileSecurity();
        security.SetOwner(new SecurityIdentifier(WellKnownSidType.BuiltinAdministratorsSid, null));
        File.SetAccessControl(tmp, security);
        if (!DsNative.MoveFileExW(tmp,""")
        text = hook(text, "Pairings.Preflight();", "MaxProbe.CheckPeripherals();")
        text = hook(text, "Pairings.Snapshot();", "")
        text = hook(text, 'try { Pairings.RestoreRemovedDuringSession(); } catch (Exception e) '
                    '{ HciLog.Info("[pairings] restore failed: " + e.Message); }', '')
        text = hook(text, "static string Ks(string path)", """
    public static string Reconnect(ulong address) {
        string mac = address.ToString("X12");
        foreach (string path in FindBtFilters(mac, Guid.Empty))
            if (path.ToUpperInvariant().Contains("{0000110B-") &&
                path.EndsWith(@"\\SRC", StringComparison.OrdinalIgnoreCase))
                return Ks(path, 0);
        return "A2DP not ready";
    }
    static string Ks(string path, int operation = 1)""")
        text = hook(text, "Id = 1, Flags = 1", "Id = operation, Flags = 1")
    elif name == "L2capMitm.cs":
        text = hook(text, "int linkType = evt[p + 9];", """int linkType = evt[p + 9];
                    if (status != 0 && AddrMatches(evt, p + 3))
                        Log("AirPods connection failed: HCI 0x" + status.ToString("X2"));""")
    return text


def build(archive, out):
    if hashlib.sha256(archive).hexdigest() != DIGEST:
        raise ValueError("Unexpected PodPC archive SHA-256")
    out.mkdir(parents=True, exist_ok=True)
    framework = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319"
    with tempfile.TemporaryDirectory() as tmp, tarfile.open(fileobj=io.BytesIO(archive)) as tf:
        sources = []
        for entry in tf:
            file = Path(entry.name)
            if not entry.isfile():
                continue
            if (file.parent.name == "hci" and file.suffix == ".cs"
                    and file.name not in ("AssemblyInfo.cs", "Pairings.cs")):
                code = tf.extractfile(entry).read().decode("utf-8-sig")
                path = Path(tmp) / file.name
                path.write_text(adapt(file.name, code), encoding="utf-8-sig")
                sources.append(path)
            elif file.name in ("LICENSE", "THIRD-PARTY-NOTICES.md") and len(file.parts) == 2:
                (out / ("PodPC-" + file.name)).write_bytes(tf.extractfile(entry).read())
        subprocess.run([framework / "csc.exe", "/nologo", "/unsafe", "/optimize+", "/platform:x64",
                        "/codepage:65001", "/main:MaxProbe", "/r:System.ServiceProcess.dll",
                        "/r:System.Security.dll", "/r:" + str(framework / "WPF/WindowsBase.dll"),
                        "/r:" + str(framework / "WPF/PresentationCore.dll"),
                        "/out:" + str(out / "MaxProbe.exe"), *sources,
                        HERE / "MaxProbe.cs", HERE / "Motion.cs", HERE / "ProbeTests.cs", HERE / "ProbeAudio.cs"],
                       check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, help="Optional local PodPC v0.11.1 codeload tar.gz")
    parser.add_argument("--out", type=Path, default=HERE / "out")
    args = parser.parse_args()
    if args.archive:
        data = args.archive.read_bytes()
    else:
        with urllib.request.urlopen(SOURCE, timeout=30) as response:
            data = response.read()
    build(data, args.out.resolve())
