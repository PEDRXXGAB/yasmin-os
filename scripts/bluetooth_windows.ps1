$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$actionName = '__ACTION__'
$address = '__ADDRESS__'
$rows = @(Get-PnpDevice -PresentOnly -Class Bluetooth -ErrorAction SilentlyContinue)
$hasRadio = $null -ne ($rows | Where-Object { $_.InstanceId -match '^(USB|PCI|ACPI)\\' } | Select-Object -First 1)
$devices = @{}
$nodes = @{}
foreach ($device in $rows) {
    if ($device.FriendlyName -and $device.InstanceId -match '^BTH(?:ENUM|LE)\\DEV_([0-9A-F]{12})(?:\\|$)') {
        $id = $Matches[1].ToUpperInvariant()
        $devices[$id] = @{ id = $id; name = $device.FriendlyName; connected = $false; paired = $true }
        $nodes[$id] = $device.InstanceId
    }
}

if ($hasRadio) {
    try {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public static class YasminBluetooth {
    [StructLayout(LayoutKind.Sequential)] struct Search {
        public uint size;
        public int authenticated, remembered, unknown, connected, inquiry;
        public byte timeout;
        public IntPtr radio;
    }
    [StructLayout(LayoutKind.Sequential)] struct SystemTime {
        private ushort year, month, dayOfWeek, day, hour, minute, second, ms;
    }
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct Device {
        public uint size;
        public ulong address;
        public uint deviceClass;
        public int connected, remembered, authenticated;
        public SystemTime lastSeen, lastUsed;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=248)] public string name;
    }
    public sealed class Row {
        public string Address;
        public string Name;
        public bool Connected, Paired;
    }
    [DllImport("bthprops.cpl")]
    static extern uint BluetoothAuthenticateDeviceEx(IntPtr parent, IntPtr radio, ref Device device, IntPtr oob, int requirements);
    [DllImport("bthprops.cpl")]
    static extern uint BluetoothSetServiceState(IntPtr radio, ref Device device, ref Guid service, uint flags);

    public static uint Pair(IntPtr parent, ulong address) {
        var device = new Device { size = (uint)Marshal.SizeOf(typeof(Device)), address = address };
        // Windows performs the actual confirmation and displays any code.
        return BluetoothAuthenticateDeviceEx(parent, IntPtr.Zero, ref device, IntPtr.Zero, 4);
    }

    public static uint EnableAudio(ulong address) {
        var device = new Device { size = (uint)Marshal.SizeOf(typeof(Device)), address = address };
        var audioSink = new Guid("0000110B-0000-1000-8000-00805F9B34FB");
        return BluetoothSetServiceState(IntPtr.Zero, ref device, ref audioSink, 1);
    }

    [DllImport("bthprops.cpl")]
    static extern IntPtr BluetoothFindFirstDevice(ref Search search, ref Device device);
    [DllImport("bthprops.cpl")]
    static extern bool BluetoothFindNextDevice(IntPtr find, ref Device device);
    [DllImport("bthprops.cpl")]
    static extern bool BluetoothFindDeviceClose(IntPtr find);

    public static List<Row> Discover(bool scan) {
        var result = new List<Row>();
        var search = new Search {
            size = (uint)Marshal.SizeOf(typeof(Search)), authenticated = 1, remembered = 1,
            unknown = 1, connected = 1, inquiry = scan ? 1 : 0, timeout = 2
        };
        var device = new Device { size = (uint)Marshal.SizeOf(typeof(Device)) };
        var find = BluetoothFindFirstDevice(ref search, ref device);
        if (find == IntPtr.Zero) return result;
        try {
            do {
                if (device.address != 0 && !String.IsNullOrWhiteSpace(device.name)) {
                    result.Add(new Row {
                        Address = device.address.ToString("X12"), Name = device.name,
                        Connected = device.connected != 0, Paired = device.authenticated != 0 || device.remembered != 0
                    });
                }
            } while (result.Count < 64 && BluetoothFindNextDevice(find, ref device));
        } finally { BluetoothFindDeviceClose(find); }
        return result;
    }
}
'@
        if ($actionName -eq 'pair') {
            Add-Type -AssemblyName System.Windows.Forms
            $ownerWindow = New-Object System.Windows.Forms.Form
            $ownerWindow.Text = 'Yasmin OS - Bluetooth'
            $ownerWindow.StartPosition = 'CenterScreen'
            $ownerWindow.Width = 370
            $ownerWindow.Height = 100
            $message = New-Object System.Windows.Forms.Label
            $message.Dock = 'Fill'
            $message.TextAlign = 'MiddleCenter'
            $message.Text = 'Confirme o pareamento no assistente do Windows.'
            $ownerWindow.Controls.Add($message)
            try {
                $ownerWindow.Show()
                $ownerWindow.Activate()
                [System.Windows.Forms.Application]::DoEvents()
                $result = [YasminBluetooth]::Pair($ownerWindow.Handle, [Convert]::ToUInt64($address,16))
            } finally { $ownerWindow.Dispose() }
            @{ code = $result } | ConvertTo-Json -Compress
            exit
        }
        if ($actionName -eq 'service') {
            $result = [YasminBluetooth]::EnableAudio([Convert]::ToUInt64($address,16))
            @{ code = $result } | ConvertTo-Json -Compress
            exit
        }
        if ($actionName -in @('scan','status')) {
            foreach ($row in [YasminBluetooth]::Discover($actionName -eq 'scan')) {
                $devices[$row.Address] = @{
                    id = $row.Address; name = $row.Name; connected = $row.Connected; paired = $row.Paired
                }
            }
        }
    } catch {
        if ($actionName -in @('pair','service')) { throw }
        # Use the PnP inventory when Classic inquiry is unavailable.
    }
}
if ($actionName -eq 'endpoints') {
    $matchesByContainer = @()
    if ($nodes.ContainsKey($address)) {
        $key = 'DEVPKEY_Device_ContainerId'
        $container = (Get-PnpDeviceProperty -InstanceId $nodes[$address] -KeyName $key -ErrorAction SilentlyContinue).Data
        if ($container -and $container -ne [Guid]::Empty) {
            foreach ($endpoint in @(Get-PnpDevice -PresentOnly -Class AudioEndpoint -ErrorAction SilentlyContinue)) {
                $prefix = 'SWD\MMDEVAPI\'
                if ($endpoint.InstanceId.StartsWith($prefix,[StringComparison]::OrdinalIgnoreCase) -and
                    (Get-PnpDeviceProperty -InstanceId $endpoint.InstanceId -KeyName $key -ErrorAction SilentlyContinue).Data -eq $container) {
                    $matchesByContainer += $endpoint.InstanceId.Substring($prefix.Length)
                }
            }
        }
    }
    @{ endpoints = @($matchesByContainer) } | ConvertTo-Json -Compress
    exit
}
if ($actionName -in @('pair','service')) { @{ code = 1167 } | ConvertTo-Json -Compress; exit }
@{ status = [int]($hasRadio -or ($devices.Count -gt 0)); devices = @($devices.Values) } | ConvertTo-Json -Depth 4 -Compress
