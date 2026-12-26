using System;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Threading;
using System.Windows.Media.Media3D;
using Microsoft.Win32;

sealed class MaxProbe : IHciSink
{
    public static readonly MaxProbe Sensor = new MaxProbe();
    static readonly Stopwatch Clock = Stopwatch.StartNew();
    static long Now { get { return Clock.ElapsedMilliseconds; } }
    static AirPodsInfo target;
    static int duration;
    static bool tone, pro;
    static string Output { get { return pro ? "A2DP" : "USB"; } }
    static volatile bool done;
    static long audioTick = -1000, frames;
    static volatile float pan;
    static long lastSample = -1000;
    struct Arrival { public byte[] Bytes; public long Time; public bool Audio; }
    static readonly BlockingCollection<Arrival> input = new BlockingCollection<Arrival>(64);
    static readonly IPEndPoint player = new IPEndPoint(IPAddress.Loopback,8000);
    static volatile bool failed;
    public static volatile bool HasPeripheral;

    public static void CheckPeripherals()
    {
        // Check both CoD (from BluetoothFindFirstDevice) and registered HID
        // profiles. Never switch a radio if a paired keyboard could be lost.
        using (var tree = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Enum\BTHENUM"))
            if (HasPeripheral || tree == null || tree.GetSubKeyNames().Any(
                key => key.StartsWith("{00001124-",StringComparison.OrdinalIgnoreCase)))
                throw new InvalidOperationException("Bluetooth HID paired or unknown. Keeping the native driver.");
    }

    public void AapFrame(byte[] b)
    {
        // Called on the transport thread. Never block or forward raw frames.
        if (b.Length >= 12 && b[4] == 0x17 && b[5] == 0)
            input.TryAdd(new Arrival { Bytes = b, Time = Now, Audio = Playing });
    }
    public void BleProximity(int rssi, ulong address, byte[] data) {}
    public void IncomingAcl() {}
    public void StatusChanged() {}
    public void Log(string message)
    {
        if (!message.Contains("[sig ") && !message.Contains("[sdp "))
            HciLog.Info("[link] " + message);
    }

    static void AudioLoop()
    {
        while (!done) {
            try {
                string id = ProbeAudio.Endpoint();
                if (id != null) {
                    using (var speaker = new ProbeAudio()) {
                        speaker.Start(id);
                        Console.WriteLine(Output + " | WASAPI started");
                        while (!done) {
                            int n = speaker.Fill(Now-Interlocked.Read(ref lastSample) < 100 ? pan : 0);
                            if (n > 0) {
                                Interlocked.Add(ref frames,n);
                                Interlocked.Exchange(ref audioTick,Now);
                            }
                            Thread.Sleep(3);
                        }
                    }
                }
            } catch (Exception e) {
                Console.WriteLine(Output + " | stream stopped, HRESULT 0x{0:X8}", e.HResult);
            }
            Thread.Sleep(500);
        }
    }

    static bool Playing { get { return Now-Interlocked.Read(ref audioTick) < 100; } }

    static void Reconnect()
    {
        try { Console.WriteLine("BT  | reconnect request: " + BtAudio.Reconnect(target.Address)); }
        catch (Exception e) { Console.WriteLine("BT  | " + e.Message); }
    }

    public static void Attach(IHciMitm link, object gate, TxWaker wake)
    {
        var worker = new Thread(() => {
            try { Sensor.Measure(link,gate,wake); }
            catch (Exception e) { failed = true; Console.Error.WriteLine(e.Message); }
            finally { HciProgram.RequestStop("probe finished"); }
        });
        worker.IsBackground = true;
        worker.Start();
    }

    byte service, started;
    int packets, total, simultaneous;
    double[] angles;
    Quaternion? neutral;
    UdpClient osc;
    long gap, longest;
    long bothSince = -1;
    void Sample(byte id, Quaternion raw, Arrival arrival)
    {
        if (id != started || Now-arrival.Time >= 100) return;
        if (!neutral.HasValue) {
            var inverse = raw;
            inverse.Invert();
            neutral = inverse;
        }
        angles = pro ? Motion.ProAngles(raw,neutral.Value) : Motion.Angles(neutral.Value * raw);
        pan = (float)angles[0];
        long t = arrival.Time;
        if (total > 0) gap = Math.Max(gap,t-lastSample);
        if (t-lastSample >= 100) bothSince = -1;
        Interlocked.Exchange(ref lastSample,t);
        total++;
        if (arrival.Audio) {
            if (bothSince < 0) bothSince = t;
            longest = Math.Max(longest,t-bothSince);
            simultaneous++;
        } else bothSince = -1;
        byte[] b = Motion.Osc(angles);
        osc.Send(b,b.Length,player);
    }

    void Measure(IHciMitm link, object gate, TxWaker wake)
    {
        Action<byte[]> send = b => {
            string error;
            lock (gate) error = link.QueueAapPayload(b);
            if (error == null) wake.Notify();
            else Console.WriteLine("AAP | " + error);
        };
        var clock = Stopwatch.StartNew();
        long nextConnect = 7500, opened = -1, report = Now, nextRequest = 0;
        int attempts = 0, stage = 0, previous = 0, requests = 0;
        Thread connecting = null;
        using (osc = new UdpClient(AddressFamily.InterNetwork)) {
            while (HciProgram.Running && clock.Elapsed.TotalSeconds < duration) {
                long t = Now;
                bool acl, open;
                lock (gate) { acl = link.AclHandle >= 0; open = link.IsAapOpen; }
                if (HciProgram.Attached && !acl && clock.ElapsedMilliseconds >= nextConnect &&
                    attempts < 5 && (connecting == null || !connecting.IsAlive)) {
                    nextConnect = clock.ElapsedMilliseconds + 12000;
                    ++attempts;
                    connecting = new Thread(Reconnect) { IsBackground=true };
                    connecting.Start();
                }
                if (!Console.IsInputRedirected && Console.KeyAvailable) {
                    var key = Console.ReadKey(true).Key;
                    if (key == ConsoleKey.Q) break;
                    if (key == ConsoleKey.R) neutral = null;
                    if (key == ConsoleKey.C) { attempts = 0; nextConnect = 0; requests = 0; }
                }
                if (!open) {
                    opened = -1; stage = 0; requests = 0; service = started = 0; neutral = null;
                    bothSince = -1;
                    Arrival stale;
                    while (input.TryTake(out stale)) {}
                } else {
                    if (opened < 0) opened = t;
                    if (stage == 0 && t-opened >= 400) {
                        send(Motion.Packet(8,1,34,0));
                        send(Motion.Packet(8,2,16,2,34,0));
                        stage = 1;
                    }
                    if (stage == 1 && service == 0 && t-opened >= 1500) {
                        foreach (byte port in new byte[] { 0,4 }) {
                            send(new byte[] { 0,0,port,0,1,0,3,0,0,0,0,0,0,0,0,0 });
                            send(new byte[] { 4,0,port,0,1,0,0 });
                        }
                        stage = 2;
                    }
                    if (stage == 2 && t-opened >= 2000) {
                        send(Motion.Packet(8,5,34,0));
                        send(Motion.Packet(8,6,16,2,34,0));
                        stage = 3;
                    }
                    // Some firmware stops the first burst as other profiles finish connecting.
                    if (service != 0 && t-opened >= 500 &&
                        (started == 0 || (t-lastSample > 1250 && t >= nextRequest && requests < 4))) {
                        Console.WriteLine("AAP | devmotion6 id={0}, requesting {1} Hz",service,pro?100:50);
                        neutral = null;
                        started = service;
                        send(Motion.SetRate(started,true,pro?10000:20000));
                        nextRequest = t + 3000;
                        requests++;
                    }
                    Arrival a;
                    if (input.TryTake(out a,5)) {
                        packets++;
                        Motion.Decode(a.Bytes,id=>service=id,(id,q)=>Sample(id,q,a));
                    }
                }
                if (Now-report >= 1000) {
                    long current = Now;
                    string playback = Playing ? "PLAY" : ProbeAudio.Endpoint()!=null ? "seen" : "off";
                    string pose = current-lastSample < 100 && angles!=null && open
                        ? String.Format("Y {0,6:F1} P {1,6:F1} R {2,6:F1}",angles[0],angles[1],angles[2])
                        : "waiting";
                    Console.WriteLine("{0,3}s | " + Output + " {1,-4} | ACL {2} AAP {3} | RT {4} | {5,4:F1} Hz | {6}",
                        clock.ElapsedMilliseconds/1000,playback,acl?1:0,open?1:0,packets,
                        (total-previous)*1000.0/(current-report),pose);
                    report=current; previous=total;
                }
                if (!open) Thread.Sleep(20);
            }
            if (started != 0 && HciProgram.Running) {
                send(Motion.SetRate(started,false));
                Thread.Sleep(120);
            }
        }
        Console.WriteLine("Pose samples {0}, max gap {1} ms",total,gap);
        if (tone)
            Console.WriteLine("Concurrent " + Output + " playback + pose: {0} samples, longest run {1} ms.",simultaneous,longest);
        Console.WriteLine("Restoring the Bluetooth adapter. Keep this window open.");
    }

    public static int Main(string[] args)
    {
        bool wait = false;
        try {
            if (args.Length == 0 && !Console.IsInputRedirected) {
                Console.WriteLine("AirPods Max 2 + Pro 3  /  Windows  /  MacinDecode\n");
                Console.WriteLine("Max 2    T   USB-C 测试音 + 头追     S   只发头追给播放器");
                Console.WriteLine("Pro 3    P   蓝牙测试音 + 头追      A   只发头追给播放器");
                Console.WriteLine("U   只测 USB-C 声音 4 秒       Q   退出\n");
                Console.WriteLine("头追需要管理员权限，会临时切换蓝牙驱动，其他蓝牙设备可能断开。");
                Console.WriteLine("Max 2 先拔掉耳机线，等姿态数据稳定后插回。按 Q 结束并等待驱动恢复。");
                var key = Console.ReadKey(true).Key;
                if (key == ConsoleKey.U) args = new[] {"--usb-test"};
                else if (key == ConsoleKey.S || key == ConsoleKey.T || key == ConsoleKey.P || key == ConsoleKey.A) {
                    string options = "--run 180 --interactive";
                    if (key == ConsoleKey.P || key == ConsoleKey.A) options += " --pro3";
                    if (key == ConsoleKey.P || key == ConsoleKey.T) options += " --tone";
                    if (!DriverSwap.IsElevated()) {
                        Process.Start(new ProcessStartInfo(typeof(MaxProbe).Assembly.Location,options)
                                      { UseShellExecute = true, Verb = "runas" });
                        return 0;
                    }
                    args = options.Split(' ');
                } else return 0;
                wait = true;
            }
            wait |= args.Contains("--interactive") && !Console.IsInputRedirected;
            return Run(args);
        }
        catch (Exception e) { Console.Error.WriteLine("ERROR | " + e.Message); return 1; }
        finally {
            if (wait) {
                Console.WriteLine("按任意键关闭");
                Console.ReadKey(true);
            }
        }
    }

    static int Run(string[] args)
    {
        string mode = args.Length == 0 ? "--check" : args[0];
        if (mode == "--selftest") {
            ProbeTests.Run();
            return HciProgram.Main(new[] {mode});
        }
        if (mode == "--restore-bluetooth" || mode == "--repair-bluetooth") {
            var backup = DriverSwap.LoadBackup();
            string why;
            var adapter = DriverSwap.FindPhysicalAdapter(out why);
            if (adapter == null || backup == null || !DriverSwap.StateDirTrusted() ||
                !adapter.InstanceId.Equals(backup.InstanceId,StringComparison.OrdinalIgnoreCase) ||
                HciServiceSetup.IsRunning() || DriverSwap.GuardBusy())
                throw new InvalidOperationException("No matching inactive MaxProbe session backup.");
            return HciProgram.Main(new[] {mode});
        }
        if (mode != "--run" && mode != "--check" && mode != "--usb-test") return 2;
        duration = mode == "--usb-test" ? 4 : 120;
        for (int i=1; i<args.Length; ++i) {
            if (args[i]=="--pro3" || args[i]=="--tone" || args[i]=="--interactive") continue;
            if (i!=1 || !int.TryParse(args[i],out duration) || duration < 1 || duration > 600)
                throw new ArgumentException("Expected [1..600 seconds] [--pro3] [--tone].");
        }
        tone = mode == "--usb-test" || args.Contains("--tone");
        pro = args.Contains("--pro3");
        if (!pro) Console.WriteLine("Max 2 | USB 05AC:1117 " + (ProbeAudio.Endpoint()!=null ? "present" : "absent"));
        if (pro && mode == "--usb-test") return 2;
        if (mode != "--usb-test") {
            var devices = HciAirPods.FindAll().Where(p=>p.ProductId==(pro?0x2027:0x202D)).ToList();
            if (devices.Count != 1) throw new InvalidOperationException("Expected one paired " + (pro?"Pro 3 (2027)":"Max 2 (202D)") + ". Found " + devices.Count);
            target = devices.Single();
            if (pro) ProbeAudio.ProAddress = target.Address;
            Console.WriteLine("BT  | {0} | {1} | AAP SDP {2}",target.Name,target.Connected?"linked":"paired",target.AapService);
            string why;
            BtAdapter a = DriverSwap.FindPhysicalAdapter(out why);
            if (a == null) throw new InvalidOperationException(why);
            Console.WriteLine("BT  | {0} {1} started={2}",a.Service,a.Inf,a.Started);
            if (!DriverSwap.IsNative(a,null)) throw new InvalidOperationException("Native Bluetooth unavailable.");
            CheckPeripherals();
            if (DriverSwap.FindUsbip() == null) throw new InvalidOperationException("Install usbip-win2 first.");
            if (mode == "--check") return 0;
            if (!DriverSwap.IsElevated()) throw new InvalidOperationException("Run --run as Administrator.");
        }
        var audio = new Thread(AudioLoop) { IsBackground=true };
        if (tone) audio.Start();
        try {
            if (mode == "--usb-test") {
                Thread.Sleep(duration*1000);
                return frames > 0 ? 0 : 3;
            }
            Console.WriteLine("Temporary Bluetooth proxy | Q stop and restore | R center | C retry | OSC 127.0.0.1:8000");
            HciLog.ToConsole = false;
            HciLog.Tap = s => {
                if (s.StartsWith("[link]") || s.Contains("ERROR") || s.Contains("FAIL") ||
                    s.Contains("stopped cleanly") || s.Contains("attach succeeded") ||
                    s.Contains("binding the adapter") || s.Contains("stop requested"))
                    Console.WriteLine(s);
            };
            int result = HciProgram.Main(new[] {"--run-console","--auto-takeover","--mac",target.Mac});
            if (result != 0 || failed) return 1;
            return Sensor.total == 0 ? 4 : 0;
        } finally {
            done = true;
            if (tone) { audio.Join(1200); Console.WriteLine(Output + " | {0} frames drained",frames); }
        }
    }
}
