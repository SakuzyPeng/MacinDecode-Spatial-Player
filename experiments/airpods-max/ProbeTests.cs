using System;
using System.Linq;
using System.Text;
using System.Windows.Media.Media3D;

static class ProbeTests
{
    static void Check(bool ok, string name)
    {
        if (!ok) throw new InvalidOperationException("Self-test failed: " + name);
    }

    public static void Run()
    {
        byte service = 0;
        int accepted = 0;
        var meta = Encoding.ASCII.GetBytes("AccessoryService\n\0\0\tdevmotion6");
        var catalog = Motion.Packet(new byte[] { 42,(byte)(4+meta.Length),8,6,18,(byte)meta.Length }
                                    .Concat(meta).ToArray());
        Action<byte> advertised = id => service = id;
        Action<byte,Quaternion> report = (id,q) => {
            Check(id == service, "sensor id");
            Check(Math.Abs(q.Y+.5) < 1e-6 && Math.Abs(Motion.Angles(q)[0]-60) < 1e-6, "Q15 yaw");
            accepted++;
        };
        Motion.Decode(catalog,advertised,report);
        Check(service == 6, "devmotion6 catalogue");
        var start = Motion.SetRate(service,true);
        Check(start.Length == 27 && start[17] == service && BitConverter.ToInt32(start,23)==20000,
              "20 ms interval");
        Check(BitConverter.ToInt32(Motion.SetRate(service,false),23)==0,"stop");
        Check(BitConverter.ToInt32(Motion.SetRate(16,true,10000),23)==10000,"Pro 3 rate");
        var home = new Quaternion(new Vector3D(0,1,0),80);
        var inverse = home;
        inverse.Invert();
        var pro = Motion.ProAngles(new Quaternion(new Vector3D(0,0,1),35)*home,inverse);
        Check(Math.Abs(pro[0]-35)<.001 && Math.Abs(pro[1])+Math.Abs(pro[2])<.001,"Pro 3 yaw");

        byte[] body = new byte[58];
        body[0]=1; body[9]=3; body[23]=0xc0;
        var frame = Motion.Packet(new byte[] { 58,62,8,6,26,58 }.Concat(body).ToArray());
        Motion.Decode(frame,advertised,report);
        Check(accepted==1,"report");
        for (int n=0; n<frame.Length; n++)
            Motion.Decode(frame.Take(n).ToArray(),advertised,report);
        frame[4]=0x58;
        Motion.Decode(frame,advertised,report);
        Motion.Decode(Motion.Packet(58,5,8,6,26,127,1),advertised,report);
        Motion.Decode(Motion.Packet(58,128),advertised,report);
        Check(accepted==1,"bad packets");

        // Same compound physical pose as MIXED in src/head_tracking/osc.rs.
        var q0 = new Quaternion(new Vector3D(0,0,1),35) * new Quaternion(new Vector3D(1,0,0),25)
                 * new Quaternion(new Vector3D(0,1,0),-10);
        var datagram = Motion.Osc(Motion.Dolby(q0.X,q0.Y,q0.Z,q0.W));
        Check(datagram.Length==28 && Encoding.ASCII.GetString(datagram,0,16)=="/ypr\0\0\0\0,fff\0\0\0\0",
              "OSC header");
        byte[] golden = { 0x42,8,0xd8,0x2b,0x41,0xd1,0x19,0xfb,0x40,0xc5,0x6a,0xef };
        for (int i=0; i<3; ++i) {
            Array.Reverse(golden,i*4,4);
            Array.Reverse(datagram,16+i*4,4);
            Check(Math.Abs(BitConverter.ToSingle(datagram,16+i*4)-BitConverter.ToSingle(golden,i*4))<.001,
                  "mixed OSC");
        }
        Console.WriteLine("Max 2 + Pro 3 motion and OSC OK");
    }
}
