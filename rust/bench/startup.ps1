# Times process start -> first window with real content, using throwaway settings.
# -Cold drops the app's files from the Windows file cache before each run.
param([Parameter(Mandatory)][string]$Exe, [string[]]$AppArgs = @('--no-integrations'), [int]$Runs = 5, [switch]$Cold, [int]$SettleSeconds = 0, [int]$SampleSeconds = 15)
$ErrorActionPreference = 'Stop'
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System; using System.Drawing; using System.Collections.Generic; using System.IO; using System.Runtime.InteropServices; using System.Text;
public static class Win {
  delegate bool Cb(IntPtr h, IntPtr l); [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; }
  [DllImport("user32.dll")] static extern bool EnumWindows(Cb c, IntPtr l); [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h); [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r); [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f); [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateFileW(string n, uint a, uint s, IntPtr sa, uint c, uint f, IntPtr t); [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  public static IntPtr Find(uint pid) { IntPtr found = IntPtr.Zero; EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); R r; if (p == pid && IsWindowVisible(h) && GetWindowRect(h, out r) && r.Ri - r.L > 300 && r.B - r.T > 200) { found = h; return false; } return true; }, IntPtr.Zero); return found; }
  public static int Colors(IntPtr h) { R r; if (!GetWindowRect(h, out r)) return 0; int w = r.Ri - r.L, y = r.B - r.T; if (w < 10 || y < 10) return 0; using (var b = new Bitmap(w, y)) { using (var g = Graphics.FromImage(b)) { var dc = g.GetHdc(); PrintWindow(h, dc, 2); g.ReleaseHdc(dc); } var s = new HashSet<int>(); for (int i = 0; i < 60; i++) for (int j = 0; j < 60; j++) s.Add(b.GetPixel(i * (w - 1) / 59, j * (y - 1) / 59).ToArgb()); return s.Count; } }
  public static void Purge(string dir) { foreach (var f in Directory.GetFiles(dir, "*", SearchOption.AllDirectories)) { var h = CreateFileW(f, 0x80000000, 7, IntPtr.Zero, 3, 0x20000000, IntPtr.Zero); if (h != new IntPtr(-1)) CloseHandle(h); } }
}
'@
[void][Win]::SetProcessDpiAwarenessContext([IntPtr](-4))
$folder = Join-Path $env:TEMP ('gtr-bench-' + [guid]::NewGuid().ToString('N')); [void](New-Item -ItemType Directory $folder)
$times = @(); $last = $null
try {
    for ($i = 0; $i -lt $Runs; $i++) {
        if ($Cold) { [Win]::Purge((Split-Path $Exe)) }
        $clock = [Diagnostics.Stopwatch]::StartNew(); $p = Start-Process $Exe -ArgumentList (@('--settings', "`"$folder\config.json`"") + $AppArgs) -PassThru; $shown = 0; $drawn = 0
        while ($clock.ElapsedMilliseconds -lt 20000) { $h = [Win]::Find([uint32]$p.Id); if ($h -ne [IntPtr]::Zero) { if (!$shown) { $shown = $clock.Elapsed.TotalMilliseconds }; if ([Win]::Colors($h) -gt 12) { $drawn = $clock.Elapsed.TotalMilliseconds; break } }; Start-Sleep -Milliseconds 4 }
        $times += [pscustomobject]@{ shown = [math]::Round($shown); drawn = [math]::Round($drawn) }
        if ($SettleSeconds -and $i -eq $Runs - 1) { Start-Sleep $SettleSeconds; $last = & "$PSScriptRoot\measure.ps1" -Id $p.Id -Seconds $SampleSeconds }
        Stop-Process -Id $p.Id -Force; $p.WaitForExit(); Start-Sleep -Milliseconds 400
    }
} finally { Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue }
$d = $times.drawn | Sort-Object; [pscustomobject]@{ exe = (Split-Path $Exe -Leaf) + " " + ($AppArgs -join " "); cold = [bool]$Cold; medianDrawnMs = $d[[int][math]::Floor($d.Count / 2)]; worstDrawnMs = $d[-1]; all = ($times | ForEach-Object { "$($_.shown)/$($_.drawn)" }) -join ' ' } | ConvertTo-Json -Compress
if ($last) { "after settling: $last" }
