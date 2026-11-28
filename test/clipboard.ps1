# Preserve the desktop's clipboard formats in memory while running the real clipboard tests.
param([Parameter(Mandatory)][ValidateSet('bench','e2e','native')][string]$Suite,
      [Parameter(ValueFromRemainingArguments)][string[]]$SuiteArgs)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
public static class AsctrlFixtureClipboard {
    [DllImport("user32", SetLastError=true)] static extern bool OpenClipboard(IntPtr owner);
    [DllImport("user32")] static extern bool CloseClipboard();
    [DllImport("user32")] static extern bool EmptyClipboard();
    [DllImport("user32", SetLastError=true)] static extern uint EnumClipboardFormats(uint previous);
    [DllImport("user32")] static extern IntPtr GetClipboardData(uint format);
    [DllImport("user32")] static extern IntPtr SetClipboardData(uint format, IntPtr data);
    [DllImport("kernel32")] static extern UIntPtr GlobalSize(IntPtr data);
    [DllImport("kernel32")] static extern IntPtr GlobalLock(IntPtr data);
    [DllImport("kernel32")] static extern bool GlobalUnlock(IntPtr data);
    [DllImport("kernel32")] static extern IntPtr GlobalAlloc(uint flags, UIntPtr size);
    [DllImport("kernel32")] static extern IntPtr GlobalFree(IntPtr data);
    [DllImport("kernel32")] static extern void SetLastError(uint code);
    static void Open(IntPtr owner) {
        for (int i=0; i<50; i++) { if (OpenClipboard(owner)) return; Thread.Sleep(20); }
        throw new Exception("Clipboard busy");
    }
    static byte[] Read(uint format) {
        var handle = GetClipboardData(format);
        int length = checked((int)GlobalSize(handle).ToUInt64());
        var ptr = GlobalLock(handle);
        if (ptr == IntPtr.Zero || length == 0) throw new Exception("Cannot snapshot clipboard format " + format);
        try { var bytes = new byte[length]; Marshal.Copy(ptr, bytes, 0, length); return bytes; }
        finally { GlobalUnlock(handle); }
    }
    static void Write(uint format, byte[] bytes) {
        var h = GlobalAlloc(0x42, (UIntPtr)bytes.Length);
        if (h == IntPtr.Zero) throw new OutOfMemoryException();
        try {
            var ptr = GlobalLock(h);
            if (ptr == IntPtr.Zero) throw new Exception("Could not lock clipboard data");
            try { Marshal.Copy(bytes, 0, ptr, bytes.Length); } finally { GlobalUnlock(h); }
            if (SetClipboardData(format,h) == IntPtr.Zero) throw new Exception("Cannot restore clipboard format " + format);
            h = IntPtr.Zero;
        } finally { if (h != IntPtr.Zero) GlobalFree(h); }
    }
    static readonly List<KeyValuePair<uint,byte[]>> saved = new List<KeyValuePair<uint,byte[]>>();
    public static void Begin(IntPtr owner, string marker) {
        Open(owner);
        try {
            uint f=0;
            for (;;) {
                SetLastError(0);
                f=EnumClipboardFormats(f);
                if (f==0) {
                    if (Marshal.GetLastWin32Error()!=0) throw new Exception("Could not enumerate the full clipboard");
                    break;
                }
                // Bitmaps, palettes, metafiles, private handles, and owner-display data
                // are not HGLOBAL payloads. Leave them in place if encountered.
                if (f==2 || f==3 || f==9 || f==14 || (f>=0x80 && f<0xC000 && f!=0x81))
                    throw new Exception("Clipboard has a non-memory format (" + f + "); use a disposable test desktop");
                saved.Add(new KeyValuePair<uint,byte[]>(f,Read(f)));
            }
            if (!EmptyClipboard()) throw new Exception("Cannot initialize clipboard fixture");
            Write(13,Encoding.Unicode.GetBytes(marker+"\0"));
        } finally { CloseClipboard(); }
    }
    public static void End(IntPtr owner, string marker) {
        Open(owner);
        try {
            string current=Encoding.Unicode.GetString(Read(13)).Split('\0')[0];
            if (current!=marker && !current.StartsWith(marker+":",StringComparison.Ordinal))
                throw new Exception("Clipboard changed outside fixture; preserving the new contents");
            if (!EmptyClipboard()) throw new Exception("Cannot restore clipboard");
            foreach (var item in saved) Write(item.Key,item.Value);
            foreach (var item in saved) if (!Read(item.Key).SequenceEqual(item.Value))
                throw new Exception("Clipboard verification failed for format " + item.Key);
        } finally { CloseClipboard(); }
    }
}
"@
$ownerWindow = New-Object System.Windows.Forms.Form
$marker = 'Asctrl clipboard fixture ' + [guid]::NewGuid()
$env:ASCTRL_TEST_CLIPBOARD = $marker
Push-Location (Join-Path $PSScriptRoot '..')
try {
    if ($Suite -eq 'native') {
        $build = & cargo test --manifest-path agent-app/src-tauri/Cargo.toml --release --locked --lib --no-run --message-format=json-render-diagnostics
        if ($LASTEXITCODE) { throw 'Native clipboard test build failed' }
        $testBins = @($build | ForEach-Object { ConvertFrom-Json $_ } | Where-Object {
            $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.executable -and $_.target.name -eq 'asctrl_agent_lib'
        })
        if ($testBins.Count -ne 1) { throw 'Could not identify the native clipboard test executable' }
        $nativeTest = $testBins[0].executable
    }
    [AsctrlFixtureClipboard]::Begin($ownerWindow.Handle, $marker)
    try {
        if ($Suite -eq 'native') {
            & $nativeTest --ignored --exact winmgr::tests::paste_preserves_rich_formats_and_newer_clipboard_contents
        } else {
            & node "test/$Suite.ts" @SuiteArgs
        }
        $code = $LASTEXITCODE
    } finally {
        [AsctrlFixtureClipboard]::End($ownerWindow.Handle, $marker)
    }
    Write-Output 'Original clipboard formats restored and verified.'
} finally {
    $ownerWindow.Dispose()
    Pop-Location
}
exit $code
