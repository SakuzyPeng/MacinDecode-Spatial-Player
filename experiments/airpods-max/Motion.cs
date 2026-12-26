using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows.Media.Media3D;

// RTBuddy devmotion6. Only catalogue and sample records from the paired
// AirPods are recognized. The service number is assigned by the firmware.
static class Motion
{
    static readonly byte[] Header = { 4, 0, 4, 0, 0x17, 0, 0, 0, 16, 0 };

    internal static byte[] Packet(params byte[] body)
    {
        return Header.Concat(BitConverter.GetBytes(checked((ushort)body.Length))).Concat(body).ToArray();
    }

    internal static byte[] SetRate(byte service, bool start, int micros = 20000)
    {
        // SensorDataWX, setting mode 2, little-endian interval in microseconds.
        byte[] period = BitConverter.GetBytes(start ? micros : 0);
        return Packet(8, (byte)(start ? 3 : 4), 66, 11, 8, service, 16, 2,
                      26, 5, 1, period[0], period[1], period[2], period[3]);
    }

    // Small bounded protobuf reader, including unknown fields. Do not let
    // a nested length borrow bytes from the next record.
    sealed class Fields
    {
        readonly byte[] b;
        readonly int end;
        int pos;
        internal int Tag, Start, Length;
        internal ulong Number;
        internal Fields(byte[] bytes, int first, int length)
        {
            b = bytes; pos = first; end = first + length;
        }

        ulong Varint()
        {
            ulong n = 0;
            for (int shift=0; shift<64; shift+=7) {
                if (pos >= end) throw new InvalidDataException();
                byte data = b[pos++];
                if (shift == 63 && data > 1) throw new InvalidDataException();
                n |= (ulong)(data & 127) << shift;
                if (data < 128) return n;
            }
            throw new InvalidDataException();
        }

        internal bool Next()
        {
            if (pos == end) return false;
            ulong key = Varint();
            if (key < 8 || key > int.MaxValue) throw new InvalidDataException();
            Tag = (int)key;
            switch (Tag & 7) {
                case 0: Number = Varint(); return true;
                case 1: Length = 8; break;
                case 5: Length = 4; break;
                case 2:
                    ulong n = Varint();
                    if (n > (ulong)(end-pos)) throw new InvalidDataException();
                    Length = (int)n;
                    break;
                default: throw new InvalidDataException();
            }
            if (Length > end-pos) throw new InvalidDataException();
            Start = pos;
            pos += Length;
            return true;
        }
    }

    internal static void Decode(byte[] b, Action<byte> catalogue, Action<byte,Quaternion> pose)
    {
        if (b.Length < 12 || BitConverter.ToUInt16(b,10) != b.Length - 12) return;
        for (int i=0; i<Header.Length; ++i) if (b[i] != Header[i]) return;
        try {
            var packet = new Fields(b,12,b.Length-12);
            while (packet.Next()) {
                bool description = packet.Tag == 42;
                if (!description && packet.Tag != 58) continue;
                var record = new Fields(b, packet.Start, packet.Length);
                byte id = 0;
                int p = 0, length = 0;
                while (record.Next()) {
                    if (record.Tag == 8 && record.Number < 128) id = (byte)record.Number;
                    if (record.Tag == (description ? 18 : 26)) {
                        p = record.Start;
                        length = record.Length;
                    }
                }
                if (id == 0 || length == 0) continue;
                if (description) {
                    string meta = Encoding.ASCII.GetString(b,p,length);
                    if (meta.Contains("AccessoryService") && meta.Contains("devmotion6")) catalogue(id);
                    continue;
                }
                if (length < 58 || b[p] != 1) continue;
                double x = BitConverter.ToInt16(b,p+20)/32768.0;
                double y = BitConverter.ToInt16(b,p+22)/32768.0;
                double z = BitConverter.ToInt16(b,p+24)/32768.0;
                double norm = x*x + y*y + z*z;
                if (norm < 1e-8 || norm > 1.001) continue;
                var q = new Quaternion(x,y,z,Math.Sqrt(Math.Max(0,1-norm)));
                q.Normalize();
                pose(id,q);
            }
        } catch (InvalidDataException) { /* incomplete or unsupported report */ }
    }

    // Rotate device axes into right/forward/up, then decompose in the
    // player's wire convention Ry(roll) Rx(pitch) Rz(yaw), not display YPR.
    internal static double[] Angles(Quaternion relative)
    {
        return Dolby(-relative.Z, relative.X, -relative.Y, relative.W);
    }

    // Pro earbuds sit at a different angle in each ear. Use gravity's
    // vertical and the lateral vector at recenter to remove the mounting tilt.
    internal static double[] ProAngles(Quaternion raw, Quaternion inverse)
    {
        var home = inverse;
        home.Invert();
        var z = new Vector3D(0,0,1);
        var m = Matrix3D.Identity;
        m.Rotate(home);
        var lateral = m.Transform(z);
        double a = Math.Atan2(lateral.Y, lateral.X) * 180/Math.PI;
        var q = new Quaternion(z,-a) * raw * inverse * new Quaternion(z,a);
        return Dolby(q.X,q.Y,q.Z,q.W);
    }

    internal static double[] Dolby(double x, double y, double z, double w)
    {
        double s = Math.Max(-1,Math.Min(1,2*(w*x-y*z)));
        bool pole = Math.Abs(s) >= 1-1e-12;
        double yaw = pole ? Math.Atan2(2*(w*z-x*y),1-2*(y*y+z*z))
                          : Math.Atan2(2*(x*y+w*z),1-2*(x*x+z*z));
        double roll = pole ? 0 : Math.Atan2(2*(x*z+w*y),1-2*(x*x+y*y));
        const double deg = 180/Math.PI;
        return new[] { yaw*deg, Math.Asin(s)*deg, roll*deg };
    }

    internal static byte[] Osc(double[] ypr)
    {
        var b = new byte[28];
        Encoding.ASCII.GetBytes("/ypr\0\0\0\0,fff").CopyTo(b,0);
        for (int i=0; i<3; ++i) {
            var n = BitConverter.GetBytes((float)ypr[i]);
            if (BitConverter.IsLittleEndian) Array.Reverse(n);
            n.CopyTo(b,16+4*i);
        }
        return b;
    }
}
