$ErrorActionPreference = "Stop"
$endpoint = '__ENDPOINT__'
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;

public static class YasminAudio {
    [StructLayout(LayoutKind.Sequential, Pack=2)] struct Format {
        public ushort tag, channels;
        public uint hz, bytes;
        public ushort align, bits, extra;
    }
    [StructLayout(LayoutKind.Sequential)] struct Header {
        public IntPtr data;
        public uint length, recorded;
        public UIntPtr user;
        public uint flags, loops;
        public IntPtr next;
        public UIntPtr reserved;
    }
    [DllImport("winmm.dll")] static extern uint waveOutGetNumDevs();
    [DllImport("winmm.dll")] static extern uint waveOutMessage(IntPtr device, uint msg, IntPtr p1, IntPtr p2);
    [DllImport("winmm.dll")] static extern uint waveOutOpen(out IntPtr handle, uint device, ref Format format, IntPtr cb, IntPtr state, uint flags);
    [DllImport("winmm.dll")] static extern uint waveOutPrepareHeader(IntPtr handle, IntPtr header, uint bytes);
    [DllImport("winmm.dll")] static extern uint waveOutWrite(IntPtr handle, IntPtr header, uint bytes);
    [DllImport("winmm.dll")] static extern uint waveOutUnprepareHeader(IntPtr handle, IntPtr header, uint bytes);
    [DllImport("winmm.dll")] static extern uint waveOutReset(IntPtr handle);
    [DllImport("winmm.dll")] static extern uint waveOutClose(IntPtr handle);

    static uint DeviceId(string endpoint) {
        if (endpoint.Length == 0) return UInt32.MaxValue;
        IntPtr size = Marshal.AllocHGlobal(4);
        try {
            for (uint i = 0; i < waveOutGetNumDevs(); i++) {
                var device = (IntPtr)(long)i;
                if (waveOutMessage(device, 0x800 + 18, size, IntPtr.Zero) != 0) continue;
                int bytes = Marshal.ReadInt32(size);
                if (bytes <= 0 || bytes > 4096) continue;
                IntPtr text = Marshal.AllocHGlobal(bytes);
                try {
                    if (waveOutMessage(device, 0x800 + 17, text, (IntPtr)bytes) == 0 &&
                        String.Equals(Marshal.PtrToStringUni(text), endpoint, StringComparison.OrdinalIgnoreCase))
                        return i;
                } finally { Marshal.FreeHGlobal(text); }
            }
        } finally { Marshal.FreeHGlobal(size); }
        throw new IOException("Endpoint de áudio indisponível.");
    }

    static void Check(uint code) {
        if (code != 0) throw new IOException("Audio Windows: " + code);
    }

    public static void Play(string endpoint) {
        var format = new Format {tag=1,channels=2,hz=48000,bytes=192000,align=4,bits=16};
        IntPtr output;
        Check(waveOutOpen(out output, DeviceId(endpoint), ref format, IntPtr.Zero, IntPtr.Zero, 0));
        uint headerSize = (uint)Marshal.SizeOf(typeof(Header));
        int flagsOffset = Marshal.OffsetOf(typeof(Header), "flags").ToInt32();
        const int chunk = 3840;
        var headers = new IntPtr[4];
        var buffers = new IntPtr[4];
        var prepared = new bool[4];
        var input = Console.OpenStandardInput();
        var samples = new byte[chunk];
        try {
            for (int i = 0; i < headers.Length; i++) {
                headers[i] = Marshal.AllocHGlobal((int)headerSize);
                buffers[i] = Marshal.AllocHGlobal(chunk);
                Marshal.StructureToPtr(new Header {data=buffers[i],length=chunk}, headers[i], false);
                Check(waveOutPrepareHeader(output, headers[i], headerSize));
                prepared[i] = true;
            }
            Console.WriteLine("READY");
            Console.Out.Flush();
            int slot = 0;
            while (true) {
                int got = 0;
                while (got < chunk) {
                    int read = input.Read(samples, got, chunk - got);
                    if (read == 0) break;
                    got += read;
                }
                if (got == 0) break;
                Array.Clear(samples, got, chunk-got);
                for (int i = 0; (Marshal.ReadInt32(headers[slot], flagsOffset) & 16) != 0; i++) {
                    if (i >= 500) throw new IOException("A saída de áudio parou de responder.");
                    Thread.Sleep(4);
                }
                Marshal.Copy(samples, 0, buffers[slot], chunk);
                Check(waveOutWrite(output, headers[slot], headerSize));
                slot = (slot + 1) % headers.Length;
            }
            if (endpoint.Length != 0) Thread.Sleep(90);
        } finally {
            waveOutReset(output);
            for(int i=0;i<headers.Length;i++) {
                if(prepared[i]) waveOutUnprepareHeader(output, headers[i], headerSize);
                if(headers[i]!=IntPtr.Zero) Marshal.FreeHGlobal(headers[i]);
                if(buffers[i]!=IntPtr.Zero) Marshal.FreeHGlobal(buffers[i]);
            }
            waveOutClose(output);
        }
    }
}
'@
[YasminAudio]::Play($endpoint)
