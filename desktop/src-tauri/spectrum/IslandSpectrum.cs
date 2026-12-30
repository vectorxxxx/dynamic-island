// Adapted from Islet src/spotify-audio.cs at 08f6f9b (MIT).
// Copyright (c) 2026 goprocker. See desktop/public/Islet-LICENSE.txt.
// One process tree per helper. No microphone, volume control, or audio storage.
using System;
using System.Diagnostics;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;

public static class IslandSpectrum
{
    const int Bands = 24, N = 1024, Rate = 44100;
    static readonly System.IO.Stream Output = Console.OpenStandardOutput();

    [MTAThread]
    public static int Main(string[] args)
    {
        if (args.Length != 1) return 1;
        // EOF on our private pipe also shuts us down if the parent crashes.
        new Thread(() => { Console.ReadLine(); Environment.Exit(0); }) { IsBackground = true }.Start();
        try
        {
            int pid = FindProcess(args[0]);
            if (pid == 0) return 2;
            Capture(pid);
            return 0;
        }
        catch (Exception) { return 3; }
    }

    internal static byte[] Bars(float[] ring, int pos)
    {
        var levels = Spectrum(ring, pos);
        var bars = new byte[4];
        for (int i = 0; i < levels.Length; i++)
        bars[i / 6] = (byte)Math.Max(bars[i / 6], levels[i]);
        return bars;
    }

    static int FindProcess(string name)
    {
        if (name == "") return 0;
        var procs = Process.GetProcessesByName(name);
        if (procs.Length == 0) return 0;
        return procs.OrderBy(p => { try { return p.StartTime; } catch { return DateTime.MaxValue; } }).First().Id;
    }

    static void Capture(int pid)
    {
        var client = Activate(pid);
        var fmt = new WAVEFORMATEX { wFormatTag = 1, nChannels = 2, nSamplesPerSec = Rate, wBitsPerSample = 16, nBlockAlign = 4, nAvgBytesPerSec = Rate * 4 };
        IntPtr pFmt = Marshal.AllocHGlobal(Marshal.SizeOf(fmt));
        IAudioCaptureClient capture = null;
        bool started = false;
        try
        {
            Marshal.StructureToPtr(fmt, pFmt, false);
            const uint LOOPBACK = 0x20000, AUTOCONVERT = 0x80000000, SRC_DEFAULT_QUALITY = 0x08000000;
            client.Initialize(0, LOOPBACK | AUTOCONVERT | SRC_DEFAULT_QUALITY, 2000000, 0, pFmt, Guid.Empty);
            Guid iidCapture = new Guid("C8ADBD64-E71E-48a0-A4DE-185C395CD317");
            capture = (IAudioCaptureClient)client.GetService(ref iidCapture);
            client.Start();
            started = true;

            var ring = new float[N];
            int ringPos = 0;
            bool gotAudio = false;
            using (var proc = Process.GetProcessById(pid))
            {
                var sw = Stopwatch.StartNew();
                while (!proc.HasExited)
                {
                    uint packet;
                    capture.GetNextPacketSize(out packet);
                    while (packet > 0)
                    {
                        IntPtr data; uint frames, flags; ulong dev, qpc;
                        capture.GetBuffer(out data, out frames, out flags, out dev, out qpc);
                        bool silent = (flags & 2) != 0;
                        for (int i = 0; i < frames; i++)
                        {
                            float v = 0;
                            if (!silent)
                            {
                                short l = Marshal.ReadInt16(data, i * 4), r = Marshal.ReadInt16(data, i * 4 + 2);
                                v = (l + r) / 65536f;
                            }
                            ring[ringPos] = v; ringPos = (ringPos + 1) % N;
                        }
                        capture.ReleaseBuffer(frames);
                        gotAudio = true;
                        capture.GetNextPacketSize(out packet);
                    }
                    if (sw.ElapsedMilliseconds >= 33)
                    {
                        sw.Restart();
                        // no packets while the player is silent: let the levels fall to zero
                        if (!gotAudio) Array.Clear(ring, 0, N);
                        gotAudio = false;
                        var bars = Bars(ring, ringPos);
                        Output.Write(bars, 0, bars.Length);
                        Output.Flush();
                    }
                    Thread.Sleep(6);
                }
            }
        }
        finally
        {
            if (started) client.Stop();
            if (capture != null) Marshal.ReleaseComObject(capture);
            Marshal.ReleaseComObject(client);
            Marshal.FreeHGlobal(pFmt);
        }
    }

    static int[] Spectrum(float[] ring, int pos)
    {
        var re = new double[N]; var im = new double[N];
        for (int i = 0; i < N; i++)
        re[i] = ring[(pos + i) % N] * (0.5 - 0.5 * Math.Cos(2 * Math.PI * i / (N - 1)));
        Fft(re, im);
        var outp = new int[Bands];
        double lo = 40, hi = 16000;
        for (int b = 0; b < Bands; b++)
        {
            double f0 = lo * Math.Pow(hi / lo, (double)b / Bands), f1 = lo * Math.Pow(hi / lo, (double)(b + 1) / Bands);
            int k0 = Math.Max(1, (int)(f0 * N / Rate)), k1 = Math.Max(k0 + 1, (int)(f1 * N / Rate));
            double m = 0;
            for (int k = k0; k < k1 && k < N / 2; k++) m = Math.Max(m, Math.Sqrt(re[k] * re[k] + im[k] * im[k]));
            double db = 20 * Math.Log10(m / (N / 4) + 1e-9);   // ~ -90..0
            outp[b] = (int)Math.Max(0, Math.Min(255, (db + 70) / 60 * 255));
        }
        return outp;
    }

    static void Fft(double[] re, double[] im)
    {
        int n = re.Length;
        for (int i = 1, j = 0; i < n; i++)
        {
            int bit = n >> 1;
            for (; (j & bit) != 0; bit >>= 1) j ^= bit;
            j ^= bit;
            if (i < j) { double t = re[i]; re[i] = re[j]; re[j] = t; t = im[i]; im[i] = im[j]; im[j] = t; }
        }
        for (int len = 2; len <= n; len <<= 1)
        {
            double ang = -2 * Math.PI / len, wr = Math.Cos(ang), wi = Math.Sin(ang);
            for (int i = 0; i < n; i += len)
            {
                double cr = 1, ci = 0;
                for (int k = 0; k < len / 2; k++)
                {
                    int a = i + k, b = a + len / 2;
                    double xr = re[b] * cr - im[b] * ci, xi = re[b] * ci + im[b] * cr;
                    re[b] = re[a] - xr; im[b] = im[a] - xi; re[a] += xr; im[a] += xi;
                    double t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t;
                }
            }
        }
    }

    // ---- process loopback activation ----

    static IAudioClient Activate(int pid)
    {
        var p = new AUDIOCLIENT_ACTIVATION_PARAMS { ActivationType = 1, TargetProcessId = (uint)pid, ProcessLoopbackMode = 0 };
        IntPtr pParams = Marshal.AllocHGlobal(Marshal.SizeOf(p));
        Marshal.StructureToPtr(p, pParams, false);
        var pv = new PROPVARIANT { vt = 65 /* VT_BLOB */, cbSize = (uint)Marshal.SizeOf(p), pBlobData = pParams };
        IntPtr pPv = Marshal.AllocHGlobal(Marshal.SizeOf(pv));
        Marshal.StructureToPtr(pv, pPv, false);

        try
        {
            var handler = new Handler();
            IActivateAudioInterfaceAsyncOperation op;
            ActivateAudioInterfaceAsync("VAD\\Process_Loopback", new Guid("1CB9AD4C-DBFA-4c32-B178-C2F568A703B2"), pPv, handler, out op);
            if (!handler.Done.WaitOne(4000)) throw new TimeoutException();
            int hr; object iface;
            op.GetActivateResult(out hr, out iface);
            if (hr != 0) Marshal.ThrowExceptionForHR(hr);
            return (IAudioClient)iface;
        }
        finally
        {
            Marshal.FreeHGlobal(pPv);
            Marshal.FreeHGlobal(pParams);
        }
    }

    [DllImport("Mmdevapi.dll", ExactSpelling = true, PreserveSig = false)]
    static extern void ActivateAudioInterfaceAsync([MarshalAs(UnmanagedType.LPWStr)] string path,
    [MarshalAs(UnmanagedType.LPStruct)] Guid riid, IntPtr activationParams,
    IActivateAudioInterfaceCompletionHandler handler, out IActivateAudioInterfaceAsyncOperation op);

    [StructLayout(LayoutKind.Sequential)]
    struct AUDIOCLIENT_ACTIVATION_PARAMS { public int ActivationType; public uint TargetProcessId; public int ProcessLoopbackMode; }

    [StructLayout(LayoutKind.Explicit)]
    struct PROPVARIANT
    {
        [FieldOffset(0)] public ushort vt;
        [FieldOffset(8)] public uint cbSize;
        [FieldOffset(16)] public IntPtr pBlobData;
    }

    [StructLayout(LayoutKind.Sequential, Pack = 2)]
    struct WAVEFORMATEX
    {
        public ushort wFormatTag, nChannels;
        public int nSamplesPerSec, nAvgBytesPerSec;
        public ushort nBlockAlign, wBitsPerSample, cbSize;
    }

    class Handler : IActivateAudioInterfaceCompletionHandler, IAgileObject
    {
        public readonly ManualResetEvent Done = new ManualResetEvent(false);
        public void ActivateCompleted(IActivateAudioInterfaceAsyncOperation op) { Done.Set(); }
    }

    [ComImport, Guid("41D949AB-9862-444A-80F6-C261334DA5EB"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IActivateAudioInterfaceCompletionHandler { void ActivateCompleted(IActivateAudioInterfaceAsyncOperation op); }

    [ComImport, Guid("72A22D78-CDE4-431D-B8CC-843A71199B6D"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IActivateAudioInterfaceAsyncOperation { void GetActivateResult(out int hr, [MarshalAs(UnmanagedType.IUnknown)] out object iface); }

    [ComImport, Guid("94ea2b94-e9cc-49e0-c0ff-ee64ca8f5b90"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAgileObject { }

    [ComImport, Guid("1CB9AD4C-DBFA-4c32-B178-C2F568A703B2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAudioClient
    {
        void Initialize(int shareMode, uint flags, long bufferDuration, long periodicity, IntPtr format, [MarshalAs(UnmanagedType.LPStruct)] Guid session);
        void GetBufferSize(out uint frames);
        void GetStreamLatency(out long latency);
        void GetCurrentPadding(out uint padding);
        void IsFormatSupported(int shareMode, IntPtr format, out IntPtr closest);
        void GetMixFormat(out IntPtr format);
        void GetDevicePeriod(out long def, out long min);
        void Start();
        void Stop();
        void Reset();
        void SetEventHandle(IntPtr h);
        [return: MarshalAs(UnmanagedType.IUnknown)] object GetService(ref Guid iid);
    }

    [ComImport, Guid("C8ADBD64-E71E-48a0-A4DE-185C395CD317"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAudioCaptureClient
    {
        void GetBuffer(out IntPtr data, out uint frames, out uint flags, out ulong devPos, out ulong qpc);
        void ReleaseBuffer(uint frames);
        void GetNextPacketSize(out uint frames);
    }
}
