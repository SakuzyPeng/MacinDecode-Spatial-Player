using System;
using System.Runtime.InteropServices;
using Microsoft.Win32;

// Bind the shared-mode client to the Max USB or Pro A2DP endpoint itself, never the
// default output (especially during a disconnect or a Bluetooth handover).
sealed class ProbeAudio : IDisposable
{
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
    class MMDevices { }
    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface Enumerator {
        void EnumAudioEndpoints(int flow, int state, out IntPtr devices);
        void GetDefaultAudioEndpoint(int flow, int role, out IntPtr device);
        void GetDevice([MarshalAs(UnmanagedType.LPWStr)] string id, out Device device);
    }
    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface Device {
        void Activate(ref Guid iid, int ctx, IntPtr args, [MarshalAs(UnmanagedType.IUnknown)] out object client);
    }
    [ComImport, Guid("1CB9AD4C-DBFA-4c32-B178-C2F568A703B2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface Client {
        void Initialize(int mode, uint flags, long duration, long period, ref Format format, IntPtr session);
        void GetBufferSize(out int frames);
        void GetStreamLatency(out long ticks);
        void GetCurrentPadding(out int frames);
        void IsFormatSupported(int mode, IntPtr fmt, IntPtr closest);
        void GetMixFormat(out IntPtr format);
        void GetDevicePeriod(out long normal, out long minimum);
        void Start();
        void Stop();
        void Reset();
        void SetEventHandle(IntPtr handle);
        void GetService(ref Guid iid, [MarshalAs(UnmanagedType.IUnknown)] out object result);
    }
    [ComImport, Guid("F294ACFC-3146-4483-A7BF-ADDCA7C260E2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface Render {
        void GetBuffer(int frames, out IntPtr buffer);
        void ReleaseBuffer(int frames, int flags);
    }
    [StructLayout(LayoutKind.Sequential, Pack=2)]
    struct Format {
        public ushort tag, channels;
        public int rate, bytesPerSecond;
        public ushort block, bits, extra;
    }

    public static ulong ProAddress;
    static bool Matches(string hardware)
    {
        if (hardware == null) return false;
        string path = hardware.ToUpperInvariant();
        if (ProAddress == 0) return path.StartsWith(@"{1}.USB\VID_05AC&PID_1117&");
        return path.StartsWith(@"{1}.BTHENUM\{0000110B-") && path.Contains(@"_VID&0001004C_PID&2027\")
            && path.Contains("&" + ProAddress.ToString("X12") + "_");
    }

    public static string Endpoint()
    {
        string found = null;
        using (var root = Registry.LocalMachine.OpenSubKey(
            @"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render"))
        {
            if (root == null) return null;
            foreach (string id in root.GetSubKeyNames())
            using (var key = root.OpenSubKey(id))
            {
                if (key == null || !Equals(key.GetValue("DeviceState"), 1)) continue;
                using (var p = key.OpenSubKey("Properties"))
                {
                    if (p == null) continue;
                    string hardware = p.GetValue("{b3f8fa53-0004-438e-9003-51a46e139bfc},2") as string;
                    if (!Matches(hardware)) continue;
                    if (found != null) return null;
                    found = "{0.0.0.00000000}." + id;
                }
            }
        }
        return found;
    }

    Client client;
    Render render;
    int capacity;
    long cursor;
    float[] samples;
    public void Start(string id)
    {
        var devices = (Enumerator)new MMDevices();
        Device device = null;
        try {
            devices.GetDevice(id, out device);
            Guid iid = typeof(Client).GUID;
            object value;
            device.Activate(ref iid, 23, IntPtr.Zero, out value);
            client = (Client)value;
            var fmt = new Format { tag=3, channels=2, rate=48000, bytesPerSecond=384000, block=8, bits=32 };
            // Request the smallest shared-mode buffer. This does not change
            // the Bluetooth encoder or the headphones' playout buffer.
            client.Initialize(0, 0x80000000, 0, 0, ref fmt, IntPtr.Zero);
            client.GetBufferSize(out capacity);
            Console.WriteLine("WASAPI | {0} frames ({1:F1} ms) shared buffer at 48 kHz", capacity, capacity/48.0);
            samples = new float[capacity*2];
            iid = typeof(Render).GUID;
            client.GetService(ref iid, out value);
            render = (Render)value;
            Fill(0);
            client.Start();
        }
        finally {
            if (device != null) Marshal.ReleaseComObject(device);
            Marshal.ReleaseComObject(devices);
        }
    }

    // Count only frames actually drained by the endpoint after Start.
    // Soft continuous tone with a simple front-source pan, no HRTF.
    public int Fill(double leftTurn)
    {
        int pending;
        client.GetCurrentPadding(out pending);
        int count = capacity - pending;
        if (count <= 0) return 0;
        double pan = Math.Max(-1,Math.Min(1,Math.Sin(leftTurn * Math.PI / 180)*1.8));
        double left = Math.Sqrt((1 - pan) * 0.5), right = Math.Sqrt((1 + pan) * 0.5);
        for (int i=0; i<count; ++i) {
            double t = (cursor++ % 48000) / 48000.0;
            double env = .82 + .18*Math.Sin(Math.PI*4*t);
            double s = .008 * env * Math.Sin(2 * Math.PI * 520 * t);
            samples[2*i] = (float)(s*left);
            samples[2*i+1] = (float)(s*right);
        }
        IntPtr destination;
        render.GetBuffer(count, out destination);
        Marshal.Copy(samples, 0, destination, 2*count);
        render.ReleaseBuffer(count, 0);
        return count;
    }
    public void Dispose()
    {
        if (render != null) Marshal.ReleaseComObject(render);
        if (client != null) {
            try { client.Stop(); } catch (COMException) { }
            Marshal.ReleaseComObject(client);
        }
    }
}
